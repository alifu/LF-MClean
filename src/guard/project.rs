//! Which folders of a project may be removed, for `purge`. The cache roots in `rules` do not apply
//! to projects, which live anywhere in the home folder, so the entry itself is what is checked: its
//! name, and the files beside it that show it is what the name suggests.

use std::fs;
use std::path::Path;

/// Gradle files that name the root of a build.
pub(crate) const SETTINGS_FILES: &[&str] = &["settings.gradle", "settings.gradle.kts"];
/// Gradle files that make a folder a module.
pub(crate) const MODULE_FILES: &[&str] = &["build.gradle", "build.gradle.kts"];
/// The folder of the iOS app of a Kotlin Multiplatform project.
pub(crate) const IOS_APP: &str = "iosApp";
const XCODE_SUFFIXES: &[&str] = &[".xcodeproj", ".xcworkspace"];
const PODFILE: &str = "Podfile";
/// The file that makes a folder a Node.js project, beside its `node_modules`.
pub(crate) const PACKAGE_FILE: &str = "package.json";
/// The file that makes a folder a Cargo package or workspace, beside its `target`.
pub(crate) const CARGO_FILE: &str = "Cargo.toml";
/// What Cargo leaves in a `target` folder: a tag file it writes itself, a cache of `rustc -vV`, or
/// the folder of a build profile. A `target` that holds none of them is not Cargo output.
const CARGO_TAG: &str = "CACHEDIR.TAG";
const CARGO_RUSTC_INFO: &str = ".rustc_info.json";
const CARGO_PROFILES: &[&str] = &["debug", "release"];
/// The end of the name of an Instruments recording, which is a folder (a bundle).
pub(crate) const TRACE_SUFFIX: &str = ".trace";
/// A file and a folder every Instruments recording has, and other `.trace` folders do not.
const TRACE_FORM: &str = "form.template";
const TRACE_CORESPACE: &str = "corespace";
/// A project is searched this many folders deep for modules.
/// `purge` searches this deep too, so what it offers is never deeper than the guard accepts.
pub(crate) const MAX_DEPTH_IN_PROJECT: usize = 8;

/// True when `entry` (inside `root`) is a folder `purge` may remove.
///
/// - `build`: beside a Gradle file, or inside `iosApp` beside an Xcode project;
/// - `.gradle`, `.kotlin`: directly in the project folder, beside a Gradle file;
/// - `Pods`: in `iosApp`, beside a `Podfile`;
/// - `node_modules`: directly in the project folder or a folder under it, beside a `package.json`;
/// - `target`: beside a `Cargo.toml`, and holding what Cargo leaves there;
/// - `*.trace`: an Instruments recording directly in the project folder (not a link).
pub(super) fn is_removable_project_folder(entry: &Path, root: &Path) -> bool {
    let (Some(name), Some(parent)) = (entry.file_name().and_then(|n| n.to_str()), entry.parent())
    else {
        return false;
    };
    let Ok(inside) = entry.strip_prefix(root) else {
        return false;
    };
    if inside.components().count() > MAX_DEPTH_IN_PROJECT {
        return false;
    }
    // A folder (or a link to one, removed as a link); a plain file named `build` is not one.
    if !fs::symlink_metadata(entry).is_ok_and(|meta| !meta.is_file()) {
        return false;
    }
    match name {
        "build" => is_gradle_folder(parent) || (is_ios_app(parent) && has_xcode_project(parent)),
        ".gradle" | ".kotlin" => parent == root && is_gradle_folder(parent),
        "Pods" => is_ios_app(parent) && has_file(parent, PODFILE),
        "node_modules" => has_file(parent, PACKAGE_FILE),
        "target" => has_file(parent, CARGO_FILE) && is_cargo_target(entry),
        _ if name.ends_with(TRACE_SUFFIX) => parent == root && is_trace_bundle(entry),
        _ => false,
    }
}

/// True when `folder` is a real folder holding what Cargo leaves in `target`. A `target` of
/// another tool (Maven, sbt) or a folder someone named so is refused.
pub(crate) fn is_cargo_target(folder: &Path) -> bool {
    let is_real_dir = |path: &Path| fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());
    is_real_dir(folder)
        && (has_file(folder, CARGO_TAG)
            || has_file(folder, CARGO_RUSTC_INFO)
            || CARGO_PROFILES
                .iter()
                .any(|profile| is_real_dir(&folder.join(profile))))
}

/// True when `folder` is a real folder holding what every Instruments recording holds.
pub(crate) fn is_trace_bundle(folder: &Path) -> bool {
    let is_real_dir = |path: &Path| fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());
    is_real_dir(folder)
        && has_file(folder, TRACE_FORM)
        && is_real_dir(&folder.join(TRACE_CORESPACE))
}

/// True when `folder` has a Gradle settings or module file: a Gradle build or one of its modules.
fn is_gradle_folder(folder: &Path) -> bool {
    has_any(folder, SETTINGS_FILES) || has_any(folder, MODULE_FILES)
}

fn is_ios_app(folder: &Path) -> bool {
    folder.file_name().is_some_and(|name| name == IOS_APP)
}

/// Files only, not links: a link named `build.gradle` proves nothing.
fn has_file(folder: &Path, name: &str) -> bool {
    fs::symlink_metadata(folder.join(name)).is_ok_and(|meta| meta.is_file())
}

fn has_any(folder: &Path, names: &[&str]) -> bool {
    names.iter().any(|name| has_file(folder, name))
}

fn has_xcode_project(folder: &Path) -> bool {
    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.file_type().is_ok_and(|kind| kind.is_dir())
            && entry
                .file_name()
                .to_str()
                .is_some_and(|name| XCODE_SUFFIXES.iter().any(|suffix| name.ends_with(suffix)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Fixture;

    fn removable(fx: &Fixture, entry: &str, root: &str) -> bool {
        is_removable_project_folder(&fx.home().join(entry), &fx.home().join(root))
    }

    fn trace(fx: &Fixture, rel: &str) {
        fx.file(&format!("{rel}/form.template"));
        fx.dir(&format!("{rel}/corespace/run1"));
    }

    #[test]
    fn an_instruments_recording_in_the_project_folder_is_removable() {
        let fx = Fixture::new();
        trace(&fx, "p/Launch_App.trace");

        assert!(removable(&fx, "p/Launch_App.trace", "p"));
    }

    #[test]
    fn a_trace_folder_that_is_not_a_recording_is_not() {
        let fx = Fixture::new();
        fx.dir("p/notes.trace");
        fx.file("p/half.trace/form.template");
        fx.file("p/file.trace");

        for entry in ["p/notes.trace", "p/half.trace", "p/file.trace"] {
            assert!(!removable(&fx, entry, "p"), "{entry}");
        }
    }

    #[test]
    fn a_recording_deeper_than_the_project_folder_or_a_link_is_not() {
        let fx = Fixture::new();
        trace(&fx, "p/sub/Deep.trace");
        trace(&fx, "elsewhere/Real.trace");
        std::os::unix::fs::symlink(
            fx.home().join("elsewhere/Real.trace"),
            fx.home().join("p/Link.trace"),
        )
        .unwrap();

        assert!(!removable(&fx, "p/sub/Deep.trace", "p"));
        assert!(!removable(&fx, "p/Link.trace", "p"));
    }

    #[test]
    fn node_modules_need_a_package_json_beside_them() {
        let fx = Fixture::new();
        fx.dir("web/node_modules/left-pad");
        fx.dir("web/packages/ui/node_modules");
        assert!(!removable(&fx, "web/node_modules", "web"));

        fx.file("web/package.json");
        fx.file("web/packages/ui/package.json");

        assert!(removable(&fx, "web/node_modules", "web"));
        assert!(removable(&fx, "web/packages/ui/node_modules", "web"));
    }

    #[test]
    fn a_plain_file_named_node_modules_is_not_removable() {
        let fx = Fixture::new();
        fx.file("web/package.json");
        fx.file("web/node_modules");

        assert!(!removable(&fx, "web/node_modules", "web"));
    }

    #[test]
    fn a_cargo_target_needs_cargo_toml_and_cargo_output() {
        let fx = Fixture::new();
        fx.dir("crate/target/debug");
        assert!(!removable(&fx, "crate/target", "crate"));

        fx.file("crate/Cargo.toml");
        assert!(removable(&fx, "crate/target", "crate"));

        fx.file("tagged/Cargo.toml");
        fx.file("tagged/target/CACHEDIR.TAG");
        assert!(removable(&fx, "tagged/target", "tagged"));
    }

    #[test]
    fn a_target_that_is_not_cargo_output_is_not_removable() {
        let fx = Fixture::new();
        fx.file("crate/Cargo.toml");
        fx.file("crate/target/notes.txt");
        fx.file("mvn/pom.xml");
        fx.dir("mvn/target/classes");

        assert!(!removable(&fx, "crate/target", "crate"));
        assert!(!removable(&fx, "mvn/target", "mvn"));
    }

    #[test]
    fn build_folders_beside_a_gradle_file_are_removable() {
        let fx = Fixture::new();
        fx.file("p/build.gradle.kts");
        fx.dir("p/build");
        fx.file("p/composeApp/build.gradle.kts");
        fx.dir("p/composeApp/build");

        assert!(removable(&fx, "p/build", "p"));
        assert!(removable(&fx, "p/composeApp/build", "p"));
    }

    #[test]
    fn a_build_folder_without_a_gradle_file_is_not() {
        let fx = Fixture::new();
        fx.dir("p/build");
        fx.file("p/settings.gradle.kts");
        fx.dir("p/docs/build");

        assert!(removable(&fx, "p/build", "p"));
        assert!(!removable(&fx, "p/docs/build", "p"));
    }

    #[test]
    fn a_link_named_like_a_gradle_file_proves_nothing() {
        let fx = Fixture::new();
        fx.dir("p/build");
        std::os::unix::fs::symlink(
            fx.file("elsewhere.kts"),
            fx.home().join("p/build.gradle.kts"),
        )
        .unwrap();

        assert!(!removable(&fx, "p/build", "p"));
    }

    #[test]
    fn the_ios_app_build_needs_an_xcode_project() {
        let fx = Fixture::new();
        fx.dir("p/iosApp/build");
        assert!(!removable(&fx, "p/iosApp/build", "p"));

        fx.dir("p/iosApp/iosApp.xcodeproj");

        assert!(removable(&fx, "p/iosApp/build", "p"));
    }

    #[test]
    fn dot_gradle_and_dot_kotlin_only_at_the_project_folder() {
        let fx = Fixture::new();
        fx.file("p/settings.gradle.kts");
        fx.dir("p/.gradle");
        fx.dir("p/.kotlin");
        fx.file("p/app/build.gradle.kts");
        fx.dir("p/app/.gradle");

        assert!(removable(&fx, "p/.gradle", "p"));
        assert!(removable(&fx, "p/.kotlin", "p"));
        assert!(!removable(&fx, "p/app/.gradle", "p"));
    }

    #[test]
    fn pods_need_a_podfile() {
        let fx = Fixture::new();
        fx.dir("p/iosApp/Pods");
        assert!(!removable(&fx, "p/iosApp/Pods", "p"));

        fx.file("p/iosApp/Podfile");

        assert!(removable(&fx, "p/iosApp/Pods", "p"));
    }

    #[test]
    fn a_plain_file_named_build_is_not_removable() {
        let fx = Fixture::new();
        fx.file("p/build.gradle.kts");
        fx.file("p/build");

        assert!(!removable(&fx, "p/build", "p"));
    }

    #[test]
    fn other_names_are_never_removable() {
        let fx = Fixture::new();
        fx.file("p/build.gradle.kts");
        for name in ["src", "gradle", "Build", "local.properties"] {
            fx.dir(&format!("p/{name}"));

            assert!(!removable(&fx, &format!("p/{name}"), "p"), "{name}");
        }
    }
}
