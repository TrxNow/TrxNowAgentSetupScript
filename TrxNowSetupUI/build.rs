fn main() {
    println!("cargo:rerun-if-env-changed=TRX_TEST_BUILD");
    // Normal builds always ask for administrator rights. TRX_TEST_BUILD=1 is only
    // for checking the window layout without elevation.
    let level = if std::env::var_os("TRX_TEST_BUILD").is_some() {
        "asInvoker"
    } else {
        "requireAdministrator"
    };
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='{level}' uiAccess='false'");
    println!("cargo:rustc-link-arg-bins=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'");
}
