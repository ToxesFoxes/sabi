//! Номер версии в свойствах файла .exe. Общий для окна и консольной утилиты.

fn main() {
    println!("cargo:rerun-if-changed=../../version.rs");
    // Дату и код коммита вписывает dist.ps1; у обычной сборки их нет.
    println!("cargo:rerun-if-env-changed=PMX_BUILD");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let build = std::env::var("PMX_BUILD").unwrap_or_else(|_| "сборка разработчика".to_owned());
    let mut resource = winresource::WindowsResource::new();
    let icon = if std::env::var("CARGO_PKG_NAME").as_deref() == Ok("mmd-app") { "sabi-dance" } else { "sabi" };
    // Первый значок показывает Проводник, второй окно берёт при светлой панели задач (sabi_ui::emblem).
    println!("cargo:rerun-if-changed=../../assets/{icon}.ico");
    println!("cargo:rerun-if-changed=../../assets/{icon}-light.ico");
    resource.set_icon(&format!("../../assets/{icon}.ico"));
    resource.set_icon_with_id(&format!("../../assets/{icon}-light.ico"), "2");
    resource
        .set("ProductName", "Sabi")
        .set(
            "FileDescription",
            match std::env::var("CARGO_PKG_NAME").unwrap().as_str() {
                "pmx-cli" => "Sabi: командная строка",
                "mmd-app" => "Sabi Dance",
                _ => "Sabi",
            },
        )
        .set("FileVersion", &version)
        .set("ProductVersion", &format!("{version} ({build})"));
    resource.compile().expect("не удалось вписать версию в .exe");
}
