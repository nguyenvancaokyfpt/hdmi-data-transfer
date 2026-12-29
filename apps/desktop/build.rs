fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    winresource::WindowsResource::new().set_icon("assets/app.ico").compile().expect("embed the icon");
}
