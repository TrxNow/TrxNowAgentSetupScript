use std::{env, fs, path::PathBuf};

/// Appends one entry of a compiled resource (.res) file, with numeric type and name.
fn resource(out: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes()); // header size
    for value in [0xFFFF, kind, 0xFFFF, name] {
        out.extend(value.to_le_bytes());
    }
    out.extend(0u32.to_le_bytes()); // data version
    out.extend(0x1030u16.to_le_bytes()); // memory flags
    out.extend(0x0409u16.to_le_bytes()); // language: US English
    out.extend([0; 8]); // version, characteristics
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

/// Turns src/app.ico into a .res file for the linker, so no resource compiler is needed.
/// The icon group gets id 1, which Explorer shows for the .exe and the window loads.
fn embed_icon() {
    println!("cargo:rerun-if-changed=src/app.ico");
    let ico = fs::read("src/app.ico").expect("src/app.ico");
    let number = |at: usize, len: usize| ico[at..at + len].iter().rev().fold(0usize, |n, b| n << 8 | *b as usize);

    // A .res file starts with an empty entry.
    let mut res = Vec::new();
    res.extend(0u32.to_le_bytes());
    res.extend(32u32.to_le_bytes());
    res.extend([0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0]);
    res.extend([0; 16]);

    let count = number(4, 2);
    let mut group = ico[..6].to_vec();
    for i in 0..count {
        let entry = 6 + i * 16;
        let (size, offset) = (number(entry + 8, 4), number(entry + 12, 4));
        let id = i as u16 + 1;
        resource(&mut res, 3, id, &ico[offset..offset + size]); // RT_ICON
        group.extend(&ico[entry..entry + 12]);
        group.extend(id.to_le_bytes());
    }
    resource(&mut res, 14, 1, &group); // RT_GROUP_ICON

    let path = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("icon.res");
    fs::write(&path, res).expect("write icon.res");
    println!("cargo:rustc-link-arg-bins={}", path.display());
}

fn main() {
    embed_icon();
    println!("cargo:rerun-if-env-changed=TRX_TEST_BUILD");
    // Normal builds always ask for administrator rights. TRX_TEST_BUILD=1 is only
    // for checking the window layout without elevation.
    let level = if env::var_os("TRX_TEST_BUILD").is_some() {
        "asInvoker"
    } else {
        "requireAdministrator"
    };
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='{level}' uiAccess='false'");
    println!("cargo:rustc-link-arg-bins=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'");
}
