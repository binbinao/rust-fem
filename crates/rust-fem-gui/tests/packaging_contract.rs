//! Packaged macOS resource contract for the Pre/Post Processor.
//!
//! Verifies that `[package.metadata.packager]` ships the three Bundled
//! Examples and the CJK font/license attribution into
//! `<App>.app/Contents/Resources/`, matching the resolver used by the app.

use std::path::{Path, PathBuf};

use rust_fem_gui::examples::{BUNDLED_EXAMPLES, BundledExamples, packaged_examples_root_for_exe};
use rust_fem_gui::fonts::CJK_FONT_ATTRIBUTION;

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn mapped_resources() -> Vec<(PathBuf, PathBuf)> {
    let manifest_path = manifest_dir().join("Cargo.toml");
    let manifest = std::fs::read_to_string(&manifest_path)
        .unwrap_or_else(|error| panic!("read {}: {error}", manifest_path.display()));

    // Extract the `resources = [ ... ]` array from `[package.metadata.packager]`.
    let resources_start = manifest
        .find("resources = [")
        .expect("[package.metadata.packager] resources array should exist");
    let resources_end = manifest[resources_start..]
        .find(']')
        .map(|offset| resources_start + offset)
        .expect("resources array should close");
    let resources = &manifest[resources_start + "resources = [".len()..resources_end];

    let mut mapped = Vec::new();
    for entry in resources.split('}') {
        let Some(entry) = entry.split('{').nth(1) else {
            continue;
        };
        let field = |name: &str| -> Option<String> {
            let start = entry.find(name)? + name.len();
            let rest = entry[start..].trim_start();
            let rest = rest.strip_prefix('=')?.trim_start();
            let rest = rest.strip_prefix('"')?;
            let end = rest.find('"')?;
            Some(rest[..end].to_string())
        };
        let source = field("src").expect("packager resource should declare `src`");
        let target = field("target").expect("packager resource should declare `target`");
        let source = PathBuf::from(source);
        let target = PathBuf::from(target);
        assert!(
            !source.is_absolute(),
            "resource src must be relative: {source:?}"
        );
        assert!(
            !target.is_absolute(),
            "resource target must be relative: {target:?}"
        );
        let resolved = manifest_dir().join(&source);
        assert!(
            resolved.exists(),
            "packager resource source does not exist: {}",
            resolved.display()
        );
        mapped.push((resolved, target));
    }
    assert!(
        !mapped.is_empty(),
        "packager resources array should declare mapped resources"
    );
    mapped
}

#[test]
fn packager_resources_ship_bundled_examples_and_font_attribution() {
    let mapped = mapped_resources();

    let names: Vec<&str> = BUNDLED_EXAMPLES
        .iter()
        .map(|example| example.name)
        .collect();
    assert_eq!(names, vec!["cantilever_q4", "stp_plate_2d", "stp_box_3d"]);

    for name in &names {
        let expected_target = Path::new("examples").join(name);
        let source = mapped
            .iter()
            .find(|(_, target)| target == &expected_target)
            .map(|(source, _)| source)
            .unwrap_or_else(|| {
                panic!(
                    "missing packager resource target {}",
                    expected_target.display()
                )
            });
        assert!(
            source.is_dir(),
            "{} should be a directory",
            source.display()
        );
        assert!(
            source.join("case.json").is_file(),
            "bundled example {name} should contain case.json"
        );
    }

    for target in [
        "assets/fonts/NotoSansSC-VF.ttf",
        "assets/fonts/OFL.txt",
        "NOTICE",
    ] {
        let source = mapped
            .iter()
            .find(|(_, entry_target)| entry_target == Path::new(target))
            .map(|(source, _)| source)
            .unwrap_or_else(|| panic!("missing packager resource target {target}"));
        assert!(source.is_file(), "{} should be a file", source.display());
        assert!(source.metadata().unwrap().len() > 0);
    }

    assert!(CJK_FONT_ATTRIBUTION.contains("OFL"));
    let notice = std::fs::read_to_string(manifest_dir().join("../../NOTICE")).unwrap();
    assert!(notice.contains("Noto Sans SC"));
    assert!(notice.contains("OFL"));
    let ofl = std::fs::read_to_string(manifest_dir().join("../../assets/fonts/OFL.txt")).unwrap();
    assert!(ofl.contains("SIL OPEN FONT LICENSE"));

    // The packaged target layout must be what `packaged_examples_root_for_exe`
    // resolves: <App>.app/Contents/Resources/examples/<name>.
    let temp = std::env::temp_dir().join(format!(
        "rust-fem-packaging-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let app = temp.join("rust-fem Pre-Post.app");
    let macos = app.join("Contents/MacOS");
    let resources = app.join("Contents/Resources");
    std::fs::create_dir_all(&macos).unwrap();
    std::fs::create_dir_all(&resources).unwrap();
    for (source, target) in &mapped {
        let destination = resources.join(target);
        if source.is_dir() {
            std::fs::create_dir_all(&destination).unwrap();
        } else {
            std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
            std::fs::write(&destination, b"fixture").unwrap();
        }
    }
    for name in &names {
        let case_path = resources.join("examples").join(name).join("case.json");
        std::fs::create_dir_all(case_path.parent().unwrap()).unwrap();
        std::fs::write(&case_path, "{}").unwrap();
    }

    let exe = macos.join("rust-fem-gui");
    let examples_root = packaged_examples_root_for_exe(&exe).expect("Resources/examples");
    assert_eq!(examples_root, resources.join("examples"));
    let examples = BundledExamples::new(examples_root);
    for name in &names {
        assert!(
            examples.dir(name).is_some(),
            "missing packaged example {name}"
        );
    }
    assert!(resources.join("assets/fonts/NotoSansSC-VF.ttf").is_file());
    assert!(resources.join("assets/fonts/OFL.txt").is_file());
    assert!(resources.join("NOTICE").is_file());

    let _ = std::fs::remove_dir_all(&temp);
}
