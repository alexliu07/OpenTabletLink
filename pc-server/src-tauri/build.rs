fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Use vendored protoc so builds do not require a system protoc binary
    let protoc = protoc_bin_vendored::protoc_bin_path()?;
    std::env::set_var("PROTOC", protoc);

    let proto_path = "../../proto/vt_protocol.proto";
    println!("cargo:rerun-if-changed={proto_path}");
    println!("cargo:rerun-if-changed=../dist");
    println!("cargo:rerun-if-changed=../dist/index.html");

    tonic_build::configure()
        .build_server(true)
        .build_client(true)
        .compile_protos(&[proto_path], &["../../proto"])?;

    tauri_build::build();
    Ok(())
}
