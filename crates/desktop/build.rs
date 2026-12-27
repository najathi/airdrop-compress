//! Gives the Windows program its icon and version details.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../../assets/icon.ico")
        .set("ProductName", "Dropfold")
        .set("FileDescription", "Dropfold")
        .compile()
        .expect("the icon should compile");
}
