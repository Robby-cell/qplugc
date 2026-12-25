use anyhow::{Context, Result, ensure};
use aws_lc_rs::{
    cipher::{
        AES_256, DecryptionContext, PaddedBlockDecryptingKey, PaddedBlockEncryptingKey,
        UnboundCipherKey,
    },
    rand::{SecureRandom, SystemRandom},
    rsa::{self, Pkcs1PrivateDecryptingKey, Pkcs1PublicEncryptingKey, PublicEncryptingKey},
    signature,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use zeroize::Zeroizing;

fn base64_field<S: serde::Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&encode(bytes))
}
#[derive(Debug, PartialEq, serde::Serialize)]
pub struct SealedData {
    #[serde(serialize_with = "base64_field")]
    pub key: Vec<u8>,
    #[serde(serialize_with = "base64_field")]
    pub iv: Vec<u8>,
    #[serde(serialize_with = "base64_field")]
    pub data: Vec<u8>,
}

pub fn encode(input: &[u8]) -> String {
    STANDARD.encode(input)
}
pub fn decode(s: &str) -> Result<Vec<u8>> {
    let mut clean: Vec<u8> = s
        .bytes()
        .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
        .collect();
    while !clean.len().is_multiple_of(4) {
        clean.push(b'=');
    }
    Ok(STANDARD.decode(clean)?)
}

pub fn encrypt_pem(data: &[u8], pem: &str) -> Result<SealedData> {
    let body: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    encrypt(
        data,
        PublicEncryptingKey::from_der(&STANDARD.decode(body)?)?,
    )
}
pub fn encrypt(plain: &[u8], public: PublicEncryptingKey) -> Result<SealedData> {
    let mut secret = Zeroizing::new([0u8; 32]);
    SystemRandom::new().fill(&mut *secret)?;
    let aes = PaddedBlockEncryptingKey::cbc_pkcs7(UnboundCipherKey::new(&AES_256, &*secret)?)?;
    let mut data = plain.to_vec();
    let ctx = aes.encrypt(&mut data)?;
    let iv = <&[u8]>::try_from(&ctx)?.to_vec();
    let rsa = Pkcs1PublicEncryptingKey::new(public)?;
    let mut key = vec![0; rsa.ciphertext_size()];
    rsa.encrypt(&*secret, &mut key)?;
    Ok(SealedData { key, iv, data })
}

// Library operation for callers with their own private key. The CLI only packages.
pub fn decrypt(sealed: &SealedData, key: &Pkcs1PrivateDecryptingKey) -> Result<Vec<u8>> {
    let mut secret = Zeroizing::new(vec![0; key.min_output_size()]);
    let bytes = key.decrypt(&sealed.key, &mut secret)?;
    ensure!(
        bytes.len() == 32 && sealed.iv.len() == 16,
        "Invalid encrypted key or IV length."
    );
    let aes = PaddedBlockDecryptingKey::cbc_pkcs7(UnboundCipherKey::new(&AES_256, bytes)?)?;
    let ctx = DecryptionContext::Iv128(sealed.iv.as_slice().try_into()?);
    let mut buf = sealed.data.clone();
    let size = aes.decrypt(&mut buf, ctx)?.len();
    buf.truncate(size);
    Ok(buf)
}

// The .NET RSAKeyValue format uses flat, base64-encoded fields.
fn field(xml: &str, name: &str) -> Result<Zeroizing<Vec<u8>>> {
    let (_, tail) = xml
        .split_once(&format!("<{name}>"))
        .with_context(|| format!("missing {name}"))?;
    let (text, _) = tail
        .split_once(&format!("</{name}>"))
        .context("Malformed key XML")?;
    let text = Zeroizing::new(text.split_whitespace().collect::<String>());
    Ok(Zeroizing::new(STANDARD.decode(text.as_bytes())?))
}
fn public(xml: &str) -> Result<rsa::PublicKeyComponents<Zeroizing<Vec<u8>>>> {
    Ok(rsa::PublicKeyComponents {
        n: field(xml, "Modulus")?,
        e: field(xml, "Exponent")?,
    })
}
pub fn sign(xml: &str, bytes: &[u8]) -> Result<Vec<u8>> {
    let pair = rsa::KeyPair::from_components(&rsa::KeyPairComponents {
        public_key: public(xml)?,
        d: field(xml, "D")?,
        p: field(xml, "P")?,
        q: field(xml, "Q")?,
        dP: field(xml, "DP")?,
        dQ: field(xml, "DQ")?,
        qInv: field(xml, "InverseQ")?,
    })?;
    let mut sig = vec![0; pair.public_modulus_len()];
    pair.sign(
        &signature::RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        bytes,
        &mut sig,
    )?;
    Ok(sig)
}
pub fn verify_data(xml: &str, bytes: &[u8], sig: &[u8]) -> Result<()> {
    Ok(public(xml)?.verify(&signature::RSA_PKCS1_2048_8192_SHA256, bytes, sig)?)
}
