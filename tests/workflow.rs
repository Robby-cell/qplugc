use std::{fs, process::Command};

use aws_lc_rs::rsa::{KeySize, Pkcs1PrivateDecryptingKey, PrivateDecryptingKey};
use tempfile::tempdir;

use qsys_tools::{
    cli, compiler, crypto,
    envelope::{self, EnvelopeKind},
    scripts,
};

#[test]
fn hybrid_roundtrip() {
    let key = PrivateDecryptingKey::generate(KeySize::Rsa2048).unwrap();
    let public = key.public_key();
    let private = Pkcs1PrivateDecryptingKey::new(key).unwrap();
    let plain = b"test plugin\0";
    let sealed = crypto::encrypt(plain, public).unwrap();
    let json = envelope::write_v1(&sealed).unwrap();
    let value = envelope::parse_strict(&json).unwrap();
    assert_eq!(envelope::detect(&value), EnvelopeKind::V1);
    let decoded = envelope::read_sealed(&value).unwrap();
    assert_eq!(crypto::decrypt(&decoded, &private).unwrap(), plain);
}

#[test]
fn envelope_helpers() {
    let s = crypto::SealedData {
        key: vec![1],
        iv: vec![2],
        data: vec![3],
    };
    let bytes = envelope::write_v2("CoreOnly", 2, &s, &s).unwrap();
    let v = envelope::parse_strict(&bytes).unwrap();
    assert_eq!(
        envelope::v2_signature_payload(&v).unwrap(),
        "CoreOnly2LuaAQ==Ag==Aw==AQ==Ag==Aw=="
    );
    let signed = envelope::append_signature(&bytes, "QQ==").unwrap();
    assert_eq!(
        envelope::parse_strict(&signed).unwrap()["signature"],
        "QQ=="
    );
    assert!(envelope::append_signature(&signed, "QQ==").is_err());
    assert!(envelope::parse_strict(br#"{"nested":[{"a":1,"\u0061":2}]}"#).is_err());
    assert!(envelope::parse_strict(&[0xff]).is_err());
    assert_eq!(crypto::decode(" Y W Jj!").unwrap(), b"abc");
}

#[test]
fn preparation() {
    let tmp = tempdir().unwrap();
    let file = tmp.path().join("info.lua");
    for (flag, expected) in [
        ("ver_maj", "2.0.0.0"),
        ("ver_min", "1.3.0.0"),
        ("ver_fix", "1.2.4.0"),
        ("ver_dev", "1.2.3.5"),
        ("ver_none", "1.2.3.4"),
        ("", "1.2.3.5"),
    ] {
        fs::write(&file, "BuildVersion = \"1.2.3.4\"\nId = \"<guid>\"\n").unwrap();
        scripts::prepare(&file, flag).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with(&format!("BuildVersion = \"{expected}\"\r\n")));
        uuid::Uuid::parse_str(text.split('"').nth(3).unwrap()).unwrap();
        scripts::prepare(&file, "ver_none").unwrap();
        assert!(scripts::prepare(&file, "CANCEL").is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
    }
}

#[test]
fn compilation_and_copy() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("main.lua"), "--[[ #include \"part.lua\" ]]\n").unwrap();
    fs::write(dir.join("part.lua"), "--[[ #include \"leaf.lua\" ]]\n").unwrap();
    fs::write(dir.join("leaf.lua"), "--[[ #encode \"data.bin\" ]]\n").unwrap();
    fs::write(dir.join("data.bin"), [0, 1, 2]).unwrap();
    assert!(
        Command::new(env!("CARGO_BIN_EXE_PLUGCC"))
            .args(["Demo", "main.lua"])
            .current_dir(dir)
            .status()
            .unwrap()
            .success()
    );
    let copied = scripts::copy_plugin(dir, "Demo", &dir.join("docs")).unwrap();
    assert_eq!(fs::read_to_string(copied).unwrap().trim(), "AAEC");
    fs::write(dir.join("leaf.lua"), "--[[ #include \"part.lua\" ]]").unwrap();
    assert!(
        compiler::compile(&dir.join("main.lua"), false)
            .unwrap()
            .contains("RECURSIVE INCLUDE")
    );
    assert!(scripts::copy_plugin(dir, "../bad", dir).is_err());
}

#[test]
fn packaging() {
    assert_eq!(cli::from_text_mode(b"ab\r\nc\x1aend"), b"ab\nc");
    let d = tempdir().unwrap();
    fs::write(
        d.path().join("demo.qplug"),
        b"header\nif Controls then\nend",
    )
    .unwrap();
    for mode in [
        "CoreOnly",
        "CoreAndEmulate",
        "CoreOnlyV3",
        "CoreAndEmulateV3",
        "Legacy",
        "3",
        "v3",
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_plugin_tool"))
            .args(["encrypt", "-i", "demo.qplug", "-m", mode])
            .current_dir(d.path())
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let legacy = mode == "Legacy";
        let path = d.path().join(if legacy {
            "demo.qplugx"
        } else {
            "demo.qplugx2"
        });
        let v = envelope::parse_strict(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            envelope::detect(&v),
            if legacy {
                EnvelopeKind::V1
            } else {
                EnvelopeKind::V2
            }
        );
        if !legacy {
            assert_eq!(
                v["mode"],
                if mode.len() < 3 {
                    "CoreAndEmulateV3"
                } else {
                    mode
                }
            );
        }
        fs::remove_file(path).unwrap();
    }
}
