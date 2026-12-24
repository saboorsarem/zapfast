//! Pure-Rust build orchestrator and APK verifier for ZapFast Android.
//!
//! This binary replaces shell scripts, Python build scripts, and Gradle with a
//! single Rust program.
//!  1. Generates a local signing keystore with JDK `keytool` when missing.
//!  2. Invokes `cargo apk build` per target triple (which configures NDK clang
//!     and llvm-ar for `rustc` and `cc`-based native code like ring/SQLite) and
//!     optionally merges single-ABI APKs into a universal APK.
//!  3. Verifies every produced APK with pure-Rust ZIP parsing and ELF header
//!     checks: confirms the `NativeActivity` binary manifest, each architecture's
//!     Rust shared library, and the complete absence of `.dex`, `.class`, Java,
//!     Kotlin, C, C++, Python, JavaScript, or shell files.

use std::env;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Abi {
    triple: &'static str,
    apk_dir: &'static str,
    emachine: u16,
    elf_class: u8,
}

const ABIS: &[Abi] = &[
    Abi {
        triple: "aarch64-linux-android",
        apk_dir: "arm64-v8a",
        emachine: 183,
        elf_class: 2,
    },
    Abi {
        triple: "armv7-linux-androideabi",
        apk_dir: "armeabi-v7a",
        emachine: 40,
        elf_class: 1,
    },
    Abi {
        triple: "x86_64-linux-android",
        apk_dir: "x86_64",
        emachine: 62,
        elf_class: 2,
    },
];

fn android_dir() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|p| {
            // target/<profile>/zapfast-android-xtask(.exe) -> manifest dir
            let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf();
            let _ = p;
            Some(manifest)
        })
        .unwrap()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn repo_dir() -> PathBuf {
    android_dir()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(".."))
}

fn home_dir() -> PathBuf {
    env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn sdk_dir() -> Result<PathBuf> {
    for key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(v) = env::var_os(key) {
            let p = PathBuf::from(v);
            if p.exists() {
                return Ok(p);
            }
        }
    }
    let default = home_dir().join("Android").join("Sdk");
    if default.exists() {
        Ok(default)
    } else {
        bail!("Android SDK not found; set ANDROID_HOME");
    }
}

fn ndk_dir(sdk: &Path) -> Result<PathBuf> {
    for key in ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "NDK_HOME"] {
        if let Some(v) = env::var_os(key) {
            let p = PathBuf::from(v);
            if p.join("source.properties").exists() {
                return Ok(p);
            }
        }
    }
    let ndks = sdk.join("ndk");
    let mut candidates: Vec<PathBuf> = fs::read_dir(&ndks)
        .with_context(|| format!("no ndk directory under {}", sdk.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("source.properties").exists())
        .collect();
    candidates.sort();
    candidates
        .pop()
        .context("no installed NDK version found under SDK/ndk")
}

fn jdk_home() -> Result<PathBuf> {
    if let Some(v) = env::var_os("JAVA_HOME") {
        let p = PathBuf::from(v);
        if p.join("bin").join(exe("java")).exists() {
            return Ok(p);
        }
    }
    let portable = home_dir().join("jdk-21");
    if portable.join("bin").join(exe("java")).exists() {
        return Ok(portable);
    }
    bail!("JDK 21 not found; set JAVA_HOME to a JDK with bin/keytool");
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

fn bat(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.bat")
    } else {
        name.to_owned()
    }
}

fn ensure_keystore(android: &Path, jdk: &Path) -> Result<(PathBuf, String)> {
    let dir = android.join("keystore");
    fs::create_dir_all(&dir)?;
    let path = dir.join("zapfast-release.keystore");
    let pass_file = dir.join("keystore-password.txt");
    let password = env::var("ZAPFAST_KEYSTORE_PASSWORD")
        .ok()
        .or_else(|| fs::read_to_string(&pass_file).ok().map(|s| s.trim().to_owned()))
        .unwrap_or_else(|| {
            let mut bytes = [0u8; 18];
            // Seed from SHA-256 of system time + pid (local throwaway signing key only).
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
                ^ u128::from(std::process::id());
            let digest = Sha256::digest(format!("{nanos}:{}", hex_encode(&bytes)).as_bytes());
            bytes.copy_from_slice(&digest[..18]);
            hex_encode(&bytes)
        });

    if !path.exists() {
        let keytool = jdk.join("bin").join(exe("keytool"));
        let status = Command::new(&keytool)
            .arg("-genkeypair")
            .arg("-v")
            .arg("-keystore")
            .arg(&path)
            .arg("-alias")
            .arg("zapfast")
            .arg("-keyalg")
            .arg("RSA")
            .arg("-keysize")
            .arg("4096")
            .arg("-validity")
            .arg("10950")
            .arg("-storepass")
            .arg(&password)
            .arg("-keypass")
            .arg(&password)
            .arg("-dname")
            .arg("CN=ZapFast Android, OU=ZapFast, O=saboorsarem, C=US")
            .status()
            .with_context(|| format!("running {}", keytool.display()))?;
        if !status.success() {
            bail!("keytool failed to generate keystore");
        }
    }
    fs::write(&pass_file, format!("{password}\n"))?;
    Ok((path, password))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_encode(&hasher.finalize()))
}

fn prepend_path(existing: Option<&OsStr>, prepend: &Path) -> String {
    let mut paths = vec![prepend.to_path_buf()];
    if let Some(e) = existing {
        paths.extend(env::split_paths(e));
    }
    env::join_paths(paths)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

struct BuiltApk {
    abi: Abi,
    path: PathBuf,
}

fn build_one(
    android: &Path,
    sdk: &Path,
    ndk: &Path,
    jdk: &Path,
    release: bool,
    abi: Abi,
    key_info: Option<&(PathBuf, String)>,
) -> Result<PathBuf> {
    let target_root = android.join("target");
    let _ = ndk;

    let mut cmd = Command::new("cargo");
    cmd.current_dir(android)
        .arg("apk")
        .arg("build")
        .arg("--target")
        .arg(abi.triple);
    if release {
        cmd.arg("--release");
    }
    cmd.env("ANDROID_HOME", sdk)
        .env("ANDROID_SDK_ROOT", sdk)
        .env("ANDROID_NDK_HOME", ndk)
        .env("JAVA_HOME", jdk)
        .env(
            "PATH",
            prepend_path(env::var_os("PATH").as_deref(), &jdk.join("bin")),
        );
    if let Some((path, pass)) = key_info {
        cmd.env("CARGO_APK_RELEASE_KEYSTORE", &path)
            .env("CARGO_APK_RELEASE_KEYSTORE_PASSWORD", pass);
    }
    eprintln!("[xtask] cargo apk build --target {}{}", abi.triple, if release { " --release" } else { "" });
    let status = cmd.status().context("spawning cargo apk")?;
    if !status.success() {
        bail!("cargo apk build failed for {}", abi.triple);
    }

    // cargo-apk (ndk-build) writes library artifacts to target/<profile>/apk/ZapFastAndroid.apk
    // (see ApkConfig::build_dir = <target_dir>/<profile>/apk and apk_name in metadata).
    let profile = if release { "release" } else { "debug" };
    let built_apk = target_root
        .join(profile)
        .join("apk")
        .join("ZapFastAndroid.apk");
    if !built_apk.is_file() {
        bail!(
            "expected APK not found at {} for {}",
            built_apk.display(),
            abi.triple
        );
    }

    let dist = android.join("dist");
    fs::create_dir_all(&dist)?;
    let dest = dist.join(format!("ZapFastAndroid-{}.apk", abi.apk_dir));
    fs::copy(&built_apk, &dest)?;
    Ok(dest)
}

/// Merge single-ABI APKs into one universal APK (pure Rust ZIP manipulation)
/// and sign it with the Android SDK's apksigner + zipalign.
fn merge_universal(
    android: &Path,
    sdk: &Path,
    built: &[BuiltApk],
    key_info: &(PathBuf, String),
) -> Result<PathBuf> {
    let first = File::open(&built[0].path)?;
    let mut src_zip = zip::ZipArchive::new(first)?;

    let out_path = android.join("dist").join("ZapFastAndroid-universal.apk");
    let tmp_path = android.join("dist").join("ZapFastAndroid-universal-unsigned.apk");
    {
        let out_file = File::create(&tmp_path)?;
        let mut out_zip = zip::ZipWriter::new(out_file);
        // lib/ and PNGs stay Stored (uncompressed); lib/ alignment is handled by zipalign.
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let deflated = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        for i in 0..src_zip.len() {
            let mut entry = src_zip.by_index(i)?;
            let name = entry.name()?.to_string();
            if name.starts_with("META-INF/") {
                continue;
            }
            let mut data = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut data)?;
            let opts = if name.starts_with("lib/") || name.ends_with(".png") {
                stored
            } else {
                deflated
            };
            out_zip.start_file(&name, opts)?;
            out_zip.write_all(&data)?;
        }
        // Add each additional ABI's lib/<abi>/... entries.
        for other in built.iter().skip(1) {
            let f = File::open(&other.path)?;
            let mut z = zip::ZipArchive::new(f)?;
            for i in 0..z.len() {
                let mut entry = z.by_index(i)?;
                let name = entry.name()?.to_string();
                if name.starts_with("lib/") {
                    let prefix = format!("lib/{}/", other.abi.apk_dir);
                    if name.starts_with(&prefix) {
                        let mut data = Vec::new();
                        entry.read_to_end(&mut data)?;
                        out_zip.start_file(&name, stored)?;
                        out_zip.write_all(&data)?;
                    }
                }
            }
        }
        out_zip.finish()?;
    }

    // zipalign + apksigner from the newest build-tools directory.
    let bt_root = sdk.join("build-tools");
    let mut bt_dirs: Vec<PathBuf> = fs::read_dir(&bt_root)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    bt_dirs.sort();
    let bt = bt_dirs.last().context("no build-tools installed")?;
    let zipalign = bt.join(exe("zipalign"));
    let apksigner = bt.join(bat("apksigner"));

    let aligned = android.join("dist").join("ZapFastAndroid-universal-aligned.apk");
    let st = Command::new(&zipalign)
        .arg("-f")
        .arg("-P")
        .arg("16")
        .arg("4")
        .arg(&tmp_path)
        .arg(&aligned)
        .status()?;
    if !st.success() {
        bail!("zipalign failed on universal APK");
    }

    let (ks, pass) = key_info;
    let st = Command::new(&apksigner)
        .arg("sign")
        .arg("--ks")
        .arg(ks)
        .arg("--ks-pass")
        .arg(format!("pass:{pass}"))
        .arg("--out")
        .arg(&out_path)
        .arg(&aligned)
        .env("JAVA_HOME", jdk_home()?)
        .env("PATH", prepend_path(env::var_os("PATH").as_deref(), &jdk_home()?.join("bin")))
        .status()?;
    if !st.success() {
        bail!("apksigner failed on universal APK");
    }
    let _ = fs::remove_file(&tmp_path);
    let _ = fs::remove_file(&aligned);
    Ok(out_path)
}

struct Verification {
    apk: PathBuf,
    size_bytes: u64,
    sha256: String,
    native_libs: Vec<(String, u64)>,
    forbidden_entries: Vec<String>,
    dex_count: usize,
    manifest_ok: bool,
}

fn verify_apk(path: &Path) -> Result<Verification> {
    let file = File::open(path)?;
    let size_bytes = file.metadata()?.len();
    let sha256 = sha256_file(path)?;
    let mut zip = zip::ZipArchive::new(file)?;
    let mut native_libs = Vec::new();
    let mut forbidden_entries = Vec::new();
    let mut dex_count = 0usize;
    let mut manifest_ok = false;

    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name()?.to_string();
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".dex") {
            dex_count += 1;
        }
        for ext in [".dex", ".class", ".java", ".kt", ".kts", ".c", ".cc", ".cpp", ".h", ".hpp", ".py", ".js", ".sh"] {
            if lower.ends_with(ext) {
                forbidden_entries.push(name.clone());
            }
        }
        if name == "AndroidManifest.xml" {
            let mut header = [0u8; 4];
            if entry.read(&mut header)? == 4 {
                // ResXMLTree binary XML type = 0x0003, header size 8 -> little-endian 03 00 08 00
                manifest_ok = header[0] == 0x03 && header[1] == 0x00 && header[2] == 0x08;
            }
        }
        if name.starts_with("lib/") && name.ends_with("libzapfast_android.so") {
            let parts: Vec<&str> = name.split('/').collect();
            let abi_dir = parts.get(1).copied().unwrap_or("");
            let mut head = [0u8; 20];
            let read = entry.read(&mut head)?;
            if read != 20 || &head[0..4] != b"\x7fELF" {
                bail!("{name} in {} is not a valid ELF shared library", path.display());
            }
            let expected = ABIS.iter().find(|a| a.apk_dir == abi_dir);
            let expected = expected.with_context(|| format!("unexpected ABI directory {abi_dir} in {}", path.display()))?;
            if head[4] != expected.elf_class {
                bail!("{name}: ELF class {} != expected {}", head[4], expected.elf_class);
            }
            let machine = u16::from_le_bytes([head[18], head[19]]);
            if machine != expected.emachine {
                bail!("{name}: e_machine {machine} != expected {}", expected.emachine);
            }
            native_libs.push((abi_dir.to_owned(), entry.size()));
        }
    }

    let report = Verification {
        apk: path.to_path_buf(),
        size_bytes,
        sha256,
        native_libs,
        forbidden_entries,
        dex_count,
        manifest_ok,
    };

    println!("=== APK VERIFICATION: {} ===", report.apk.display());
    println!("  File size:          {} bytes", report.size_bytes);
    println!("  SHA-256:            {}", report.sha256);
    println!("  Binary manifest:    {}", if report.manifest_ok { "OK (AXML)" } else { "MISSING/INVALID" });
    for (abi, size) in &report.native_libs {
        println!("  Rust ELF .so:       lib/{abi}/libzapfast_android.so ({size} bytes, machine verified)");
    }
    println!("  classes*.dex files: {} (zero Java/Kotlin bytecode)", report.dex_count);
    println!(
        "  Foreign code files: {} (Java/Kotlin/C/C++/JS/Python/Shell)",
        report.forbidden_entries.len()
    );

    if !report.manifest_ok {
        bail!("{} lacks a binary AndroidManifest.xml", path.display());
    }
    if report.native_libs.is_empty() {
        bail!("{} contains no libzapfast_android.so", path.display());
    }
    if report.dex_count != 0 || !report.forbidden_entries.is_empty() {
        bail!(
            "{} contains non-Rust code entries: {:?}",
            path.display(),
            report.forbidden_entries
        );
    }
    Ok(report)
}

fn run_tests(android: &Path) -> Result<()> {
    let status = Command::new("cargo")
        .current_dir(android)
        .arg("test")
        .arg("--lib")
        .env(
            "PATH",
            prepend_path(env::var_os("PATH").as_deref(), &home_dir().join(".cargo").join("bin")),
        )
        .status()?;
    if !status.success() {
        bail!("cargo test failed");
    }
    Ok(())
}

fn print_usage() {
    println!(
        "ZapFast Android pure-Rust build tool\n\
         Usage: cargo run --manifest-path android/xtask/Cargo.toml -- <command> [options]\n\n\
         Commands:\n\
         build [--release|--debug] [--all-abis] [--abi <triple>] [--universal] [--install]\n\
         verify [--all-apks]\n\
         test\n\n\
         Defaults: release build for aarch64-linux-android, verified after packaging."
    );
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        print_usage();
        return Ok(());
    };

    let android = android_dir();
    let repo = repo_dir();
    let _ = repo;

    match cmd {
        "test" => run_tests(&android),
        "verify" => {
            let dist = android.join("dist");
            let mut any = false;
            for entry in fs::read_dir(&dist)? {
                let p = entry?.path();
                if p.extension() == Some(OsStr::new("apk")) {
                    verify_apk(&p)?;
                    any = true;
                }
            }
            if !any {
                bail!("no APKs in {}", dist.display());
            }
            println!("ALL APKS VERIFIED OK");
            Ok(())
        }
        "build" => {
            let release = !args.iter().any(|a| a == "--debug");
            let all_abis = args.iter().any(|a| a == "--all-abis");
            let universal = args.iter().any(|a| a == "--universal") || all_abis;
            let install = args.iter().any(|a| a == "--install");
            let mut selected: Vec<Abi> = Vec::new();
            let mut i = 0;
            while i < args.len() {
                if args[i] == "--abi" {
                    if let Some(triple) = args.get(i + 1) {
                        let abi = ABIS
                            .iter()
                            .find(|a| a.triple == triple)
                            .with_context(|| format!("unknown ABI triple {triple}"))?;
                        selected.push(*abi);
                    }
                    i += 1;
                }
                i += 1;
            }
            if selected.is_empty() {
                if all_abis {
                    selected = ABIS.to_vec();
                } else {
                    selected.push(ABIS[0]);
                }
            }

            let sdk = sdk_dir()?;
            let ndk = ndk_dir(&sdk)?;
            let jdk = jdk_home()?;
            println!("[xtask] SDK:  {}", sdk.display());
            println!("[xtask] NDK:  {}", ndk.display());
            println!("[xtask] JDK:  {}", jdk.display());

            let keystore = if release {
                Some(ensure_keystore(&android, &jdk)?)
            } else {
                None
            };

            let mut built = Vec::new();
            for abi in selected {
                let path = build_one(
                    &android,
                    &sdk,
                    &ndk,
                    &jdk,
                    release,
                    abi,
                    keystore.as_ref(),
                )?;
                verify_apk(&path)?;
                built.push(BuiltApk { abi, path });
            }

            if universal && built.len() > 1 {
                let ks = match &keystore {
                    Some(k) => k.clone(),
                    None => {
                        // For debug multi-ABI merges, generate a local release-style keystore to sign consistently.
                        ensure_keystore(&android, &jdk)?
                    }
                };
                let u = merge_universal(&android, &sdk, &built, &ks)?;
                verify_apk(&u)?;
            }

            if install {
                let platform_tools = sdk.join("platform-tools").join(exe("adb"));
                let target_apk = if universal && built.len() > 1 {
                    android.join("dist").join("ZapFastAndroid-universal.apk")
                } else {
                    built[0].path.clone()
                };
                let st = Command::new(&platform_tools)
                    .arg("install")
                    .arg("-r")
                    .arg(&target_apk)
                    .status()?;
                if !st.success() {
                    bail!("adb install failed (is a device/emulator connected and authorized?)");
                }
            }

            println!("BUILD + VERIFICATION COMPLETED SUCCESSFULLY");
            Ok(())
        }
        _ => {
            print_usage();
            Ok(())
        }
    }
}
