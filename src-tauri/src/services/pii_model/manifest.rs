//! Pinned manifest for the optional local PII model. Copied from the fixed
//! otools-ai-switch v0.6.2 source; a mirror only changes transport, not trust.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Artifact {
    pub name: &'static str,
    pub rel: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

pub const HF_REV: &str = "7216b6a3b897ef903d4b1ba367ae6fb95b0fa5e4";
pub const HF_BASE: &str = "https://huggingface.co/QuantumNous/astrlink-guard/resolve";

pub const MODEL_FILES: &[Artifact] = &[
    Artifact {
        name: "model_int8.onnx",
        rel: "int8/model_int8.onnx",
        size: 330_781,
        sha256: "0a070d3113615e33ba3b84d6bd486f663a377c04c4b056e7381732179f51832a",
    },
    Artifact {
        name: "model_int8.onnx_data",
        rel: "int8/model_int8.onnx_data",
        size: 37_124_608,
        sha256: "0ba34216ceead01e0ae2dfd8e46d52b67e7aee80b04f722d9b758613a91c0067",
    },
    Artifact {
        name: "tokenizer.json",
        rel: "int8/tokenizer.json",
        size: 1_502_881,
        sha256: "0cf3b235ef125658015a6c8026a5fe6f28088bf825101a990ec18a10200feef4",
    },
    Artifact {
        name: "labels.json",
        rel: "int8/labels.json",
        size: 768,
        sha256: "1a81b6cdcedbc8481b956109df303a84fbbef84cc2229bf3a26c80237dc1f120",
    },
    Artifact {
        name: "config.json",
        rel: "int8/config.json",
        size: 1_804,
        sha256: "2c20003590d642e273c03c4c7c82d9849fa75f64bf29a71ec0a0c9a20ba4a150",
    },
];

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
pub fn ort_asset() -> Option<Artifact> {
    let asset = if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some((
            "onnxruntime-win-x64-1.22.0.zip",
            72_368_545u64,
            "174c616efc0271194488642a72f1a514e01487da4dfe84c49296d66e40ebe0da",
        ))
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some((
            "onnxruntime-linux-x64-1.22.0.tgz",
            7_798_730u64,
            "8344d55f93d5bc5021ce342db50f62079daf39aaafb5d311a451846228be49b3",
        ))
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some((
            "onnxruntime-osx-arm64-1.22.0.tgz",
            25_943_843u64,
            "cab6dcbd77e7ec775390e7b73a8939d45fec3379b017c7cb74f5b204c1a1cc07",
        ))
    } else {
        None
    }?;
    Some(Artifact {
        name: asset.0,
        rel: asset.0,
        size: asset.1,
        sha256: asset.2,
    })
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub fn ort_asset() -> Option<Artifact> {
    None
}

pub fn all_artifacts() -> Vec<Artifact> {
    let mut artifacts = MODEL_FILES.to_vec();
    if let Some(ort) = ort_asset() {
        artifacts.push(ort);
    }
    artifacts
}

pub fn resolve_url(artifact: &Artifact, mirror: Option<&str>) -> String {
    match mirror.map(str::trim).filter(|value| !value.is_empty()) {
        Some(mirror) => format!("{}/{}", mirror.trim_end_matches('/'), artifact.rel),
        None if artifact.name.starts_with("onnxruntime-") => format!(
            "https://github.com/microsoft/onnxruntime/releases/download/v1.22.0/{}",
            artifact.name
        ),
        None => format!("{HF_BASE}/{HF_REV}/{}", artifact.rel),
    }
}

/// Verify exact size and SHA-256. No diagnostic includes file contents.
pub fn verify_file(path: &std::path::Path, artifact: &Artifact) -> Result<u64, String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let metadata =
        std::fs::symlink_metadata(path).map_err(|_| "artifact unavailable".to_string())?;
    if !metadata.is_file() || metadata.len() != artifact.size {
        return Err("size or file type mismatch".into());
    }
    let mut file = std::fs::File::open(path).map_err(|_| "artifact unavailable".to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|_| "artifact read failed".to_string())?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    let actual = format!("{:x}", hasher.finalize());
    if actual != artifact.sha256 {
        return Err("hash mismatch".into());
    }
    Ok(artifact.size)
}

pub fn ort_library_file_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    }
}
