use std::{collections::BTreeMap, env, fmt::Write, fs, path::PathBuf};

type Catalog = BTreeMap<String, String>;

fn read(path: &str) -> Catalog {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(native_calls)");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    if os == "ios" || (os == "macos" && cfg!(feature = "desktop")) {
        println!("cargo:rustc-cfg=native_calls");
    }
    if let Ok(bin) = env::var("DEP_FEDERRA_CALLS_BIN") {
        println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
        if env::var("PROFILE").as_deref() == Ok("debug") {
            println!("cargo:rustc-link-arg=-Wl,-rpath,{bin}");
        }
    }
    println!("cargo:rerun-if-changed=locales");
    let mut languages: Vec<_> = fs::read_dir("locales")
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
        .collect();
    languages.sort();
    let base = read("locales/en.json");
    let catalogs: Vec<_> = languages
        .iter()
        .map(|lang| {
            let catalog = read(&format!("locales/{lang}.json"));
            assert!(
                base.keys().eq(catalog.keys()),
                "{lang}: translation keys differ from English"
            );
            assert!(
                catalog.values().all(|v| !v.trim().is_empty()),
                "{lang}: empty translation"
            );
            catalog
        })
        .collect();
    let mut out = format!("pub const LANGUAGES: &[&str] = &{languages:?};\n");
    for (key, template) in base {
        let values: Vec<_> = catalogs.iter().map(|c| &c[&key]).collect();
        if !template.contains('{') {
            writeln!(
                out,
                "pub fn {key}() -> &'static str {{ {values:?}[super::index()] }}"
            )
            .unwrap();
            continue;
        }
        // Named captures precede positional arguments. Rust checks every translated format.
        let mut params = vec![];
        for part in template.split('{').skip(1) {
            let name = part.split_once('}').unwrap().0;
            if !name.is_empty() {
                params.push(format!("{name}: &impl std::fmt::Display"));
            }
        }
        let mut args = String::new();
        for i in 0..template.matches("{}").count() {
            params.push(format!("arg{i}: impl std::fmt::Display"));
            write!(args, ", arg{i}").unwrap();
        }
        writeln!(
            out,
            "pub fn {key}({}) -> String {{ match super::index() {{",
            params.join(", ")
        )
        .unwrap();
        for (i, value) in values.iter().enumerate() {
            writeln!(out, "{i} => format!({value:?}{args}),").unwrap();
        }
        out.push_str("_ => unreachable!(), } }\n");
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("translations.rs"),
        out,
    )
    .unwrap();
}
