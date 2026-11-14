//! Generates Rust types from the protobuf schema.
//!
//! Uses `protox` (a protobuf compiler written in Rust), so building the
//! workspace doesn't require `protoc` to be installed.

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let proto_root = manifest_dir.join("../../proto");
    let schema = proto_root.join("passa/v1/passa.proto");

    println!("cargo:rerun-if-changed={}", proto_root.display());

    let descriptors = protox::compile([&schema], [&proto_root])?;
    prost_build::Config::new().compile_fds(descriptors)?;
    Ok(())
}
