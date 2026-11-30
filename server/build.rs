// MySQL's macOS client library is installed as @rpath/libmysqlclient.*.dylib, and mysqlclient-sys only adds it to the
// link search path, so binaries built against it abort at launch ("Library not loaded ... no LC_RPATH's found")
// unless DYLD_LIBRARY_PATH is set. This embeds the library's directory as an rpath in macOS builds (the server, the
// CLI and the tests). Linux finds the library on the system path, so it's left alone.
//
// The official MySQL package also ships its own libssl/libcrypto in that directory, with bare install names
// ("libssl.3.dylib") that dyld can't find through an rpath. OpenSSL's own directory is put on the link search path
// first, so -lssl/-lcrypto resolve to a copy with an absolute install name (e.g. Homebrew's) instead.

use std::env;
use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=MYSQLCLIENT_LIB_DIR");
    println!("cargo::rerun-if-env-changed=OPENSSL_LIB_DIR");
    println!("cargo::rerun-if-env-changed=OPENSSL_DIR");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    // Where openssl-sys looks: OPENSSL_LIB_DIR, OPENSSL_DIR, pkg-config, then Homebrew.
    let openssl = env::var("OPENSSL_LIB_DIR").ok()
        .or_else(|| env::var("OPENSSL_DIR").ok().map(|dir| format!("{dir}/lib")))
        .or_else(|| output("pkg-config", &["--variable=libdir", "openssl"]))
        .or_else(|| output("brew", &["--prefix", "openssl@3"]).map(|dir| format!("{dir}/lib")));
    if let Some(dir) = openssl {
        println!("cargo::rustc-link-search=native={dir}");
    }

    // The same places mysqlclient-sys looks, roughly in its order.
    let dir = env::var("MYSQLCLIENT_LIB_DIR").ok()
        .or_else(|| output("pkg-config", &["--variable=libdir", "mysqlclient"]))
        .or_else(|| output("pkg-config", &["--variable=libdir", "libmariadb"]))
        .or_else(|| output("mysql_config", &["--variable=pkglibdir"]));

    match dir {
        Some(dir) => println!("cargo::rustc-link-arg=-Wl,-rpath,{dir}"),
        None => println!("cargo::warning=Couldn't find the MySQL client library's directory; set MYSQLCLIENT_LIB_DIR, or the binary may not start"),
    }
}

fn output(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}
