//! Staging tree generation (spec §14.5 web, §15.5 native) plus the §20
//! post-stage validation pass.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::builder::locate_native_binary;
use crate::config::{Project, Runtime};
use crate::control::{render_control, render_postinst, render_postrm, render_prerm};
use crate::error::{PyxisError, Result};
use crate::manifest::AppInfo;

fn io_err(context: &str, e: std::io::Error) -> PyxisError {
    PyxisError::Package(format!("{context}: {e}"))
}

/// Build the IPK filesystem tree under `.pyxis/pkg/` and return the manifest
/// that was staged. Assumes the payload has already been built.
pub fn stage(project: &Project) -> Result<AppInfo> {
    let appinfo = AppInfo::from_project(project)?;
    let pkg_dir = project.stage_pkg_dir();
    if pkg_dir.exists() {
        fs::remove_dir_all(&pkg_dir).map_err(|e| io_err("clearing stage dir", e))?;
    }
    let control_dir = pkg_dir.join("CONTROL");
    fs::create_dir_all(&control_dir).map_err(|e| io_err("creating CONTROL", e))?;

    // Package metadata
    fs::write(control_dir.join("control"), render_control(project))
        .map_err(|e| io_err("writing control", e))?;
    write_maintainer_scripts(project, &control_dir)?;

    // App root: <id>/, relative to opkg's dest root (/var/lib/pyxis/apps).
    let app_root = pkg_dir.join(project.app_dir_in_package());
    fs::create_dir_all(&app_root).map_err(|e| io_err("creating app root", e))?;

    match project.config.runtime {
        Runtime::Web => {
            let payload = project.web_out_dir();
            if !payload.is_dir() {
                return Err(PyxisError::Package(format!(
                    "web payload not found at {}; run `pyxis build` first",
                    payload.display()
                )));
            }
            copy_tree(&payload, &app_root)?;
        }
        Runtime::Native => {
            let binary = locate_native_binary(project)?;
            let bin_name = project.binary_name().unwrap();
            // `validate` refuses `system-bin`: the binary lives in the app root.
            let dest = app_root.join("bin").join(bin_name);
            fs::create_dir_all(dest.parent().unwrap()).map_err(|e| io_err("creating bin dir", e))?;
            fs::copy(&binary, &dest).map_err(|e| io_err("copying binary", e))?;
            fs::set_permissions(&dest, fs::Permissions::from_mode(0o755))
                .map_err(|e| io_err("chmod binary", e))?;
        }
    }

    // Companion service units (spec §11)
    for svc in project.services() {
        let src = project.root.join(&svc.unit);
        let dest = project
            .staged_path(&project.service_unit_install_path(&svc.unit))
            .expect("service units install under the apps root");
        fs::create_dir_all(dest.parent().unwrap())
            .map_err(|e| io_err("creating service dir", e))?;
        fs::copy(&src, &dest).map_err(|e| io_err("copying service unit", e))?;
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o644))
            .map_err(|e| io_err("chmod service unit", e))?;
    }

    // Icon + manifest into the app root
    let icon_src = project.root.join(&project.config.icon);
    fs::copy(&icon_src, app_root.join(&appinfo.icon)).map_err(|e| io_err("copying icon", e))?;
    fs::write(app_root.join("appinfo.json"), appinfo.to_json())
        .map_err(|e| io_err("writing appinfo.json", e))?;

    normalize_permissions(&pkg_dir)?;
    validate_stage(project, &appinfo)?;
    Ok(appinfo)
}

/// Normalize the staged tree to package-standard modes: directories 0755,
/// executables (maintainer scripts, native binaries) 0755, everything else
/// 0644. Without this the payload inherits whatever the developer's umask
/// produced — commonly 0664/0775, which would ship group-writable files
/// into a root-owned system directory. Applied to the staging tree rather
/// than at archive time so `opkg-build` and the built-in writer agree.
fn normalize_permissions(dir: &Path) -> Result<()> {
    for entry in fs::read_dir(dir).map_err(|e| io_err("reading stage dir", e))? {
        let entry = entry.map_err(|e| io_err("reading stage entry", e))?;
        let path = entry.path();
        let meta = entry.metadata().map_err(|e| io_err("stat stage entry", e))?;
        if meta.is_dir() {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
                .map_err(|e| io_err("chmod stage dir", e))?;
            normalize_permissions(&path)?;
        } else if meta.is_file() {
            let executable = meta.permissions().mode() & 0o111 != 0;
            let mode = if executable { 0o755 } else { 0o644 };
            fs::set_permissions(&path, fs::Permissions::from_mode(mode))
                .map_err(|e| io_err("chmod stage file", e))?;
        }
    }
    Ok(())
}

/// Write `postinst`/`prerm`/`postrm` (and optionally `preinst`) into
/// CONTROL/. A developer-provided script at `<project>/packaging/<name>`
/// overrides the generated one verbatim (spec §9's standardized-but-
/// customizable maintainer script model); `preinst` is only emitted when
/// provided, since there is no generated default for it.
fn write_maintainer_scripts(project: &Project, control_dir: &Path) -> Result<()> {
    let generated: [(&str, Option<String>); 4] = [
        ("preinst", None),
        ("postinst", Some(render_postinst(project))),
        ("prerm", Some(render_prerm(project))),
        ("postrm", Some(render_postrm(project))),
    ];
    for (name, default_body) in generated {
        let override_path = project.root.join("packaging").join(name);
        let body = if override_path.is_file() {
            Some(
                fs::read_to_string(&override_path)
                    .map_err(|e| io_err(&format!("reading packaging/{name}"), e))?,
            )
        } else {
            default_body
        };
        let Some(body) = body else { continue };
        if !body.starts_with("#!/bin/sh") {
            return Err(PyxisError::Package(format!(
                "maintainer script {name} must begin with #!/bin/sh (spec section 9.1)"
            )));
        }
        let dest = control_dir.join(name);
        fs::write(&dest, body).map_err(|e| io_err(&format!("writing {name}"), e))?;
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o755))
            .map_err(|e| io_err(&format!("chmod {name}"), e))?;
    }
    Ok(())
}

/// Recursive copy of the built web payload into the staged app root.
/// Skips `.ipk` artifacts and the toolchain's own `pkg/` staging output so a
/// `dist/`-based builder output can coexist with the `dist/` artifact dir.
fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    for entry in fs::read_dir(src).map_err(|e| io_err("reading payload dir", e))? {
        let entry = entry.map_err(|e| io_err("reading payload entry", e))?;
        let path = entry.path();
        let name = entry.file_name();
        let dest = dst.join(&name);
        let ty = entry.file_type().map_err(|e| io_err("stat payload entry", e))?;
        if ty.is_dir() {
            if name == "pkg" && src.file_name().map(|n| n == "dist").unwrap_or(false) {
                continue;
            }
            fs::create_dir_all(&dest).map_err(|e| io_err("creating payload dir", e))?;
            copy_tree(&path, &dest)?;
        } else if ty.is_file() {
            if name.to_string_lossy().ends_with(".ipk") {
                continue;
            }
            fs::copy(&path, &dest).map_err(|e| io_err("copying payload file", e))?;
        }
    }
    Ok(())
}

/// Spec §20 validation against the staged tree.
fn validate_stage(project: &Project, appinfo: &AppInfo) -> Result<()> {
    let pkg_dir = project.stage_pkg_dir();
    let app_root = pkg_dir.join(project.app_dir_in_package());

    // opkg's dest is the apps root, so a payload entry outside `<id>/` would
    // be unpacked into a sibling app's directory (or opkg's own state).
    for entry in fs::read_dir(&pkg_dir).map_err(|e| io_err("reading stage dir", e))? {
        let name = entry.map_err(|e| io_err("reading stage entry", e))?.file_name();
        if name != "CONTROL" && name != project.app_dir_in_package() {
            return Err(PyxisError::Package(format!(
                "staged tree has `{}` beside the app root; every payload path must be under `{}/`",
                name.to_string_lossy(),
                project.app_dir_in_package()
            )));
        }
    }

    if !app_root.join("appinfo.json").is_file() {
        return Err(PyxisError::Package("staged app root missing appinfo.json".into()));
    }
    if !app_root.join(&appinfo.icon).is_file() {
        return Err(PyxisError::Package(format!("staged app root missing icon {}", appinfo.icon)));
    }
    match project.config.runtime {
        Runtime::Web => {
            if !app_root.join(&appinfo.main).is_file() {
                return Err(PyxisError::Package(format!(
                    "web entry `{}` not present in staged payload",
                    appinfo.main
                )));
            }
        }
        Runtime::Native => {
            let staged_main = project.staged_path(&appinfo.main).ok_or_else(|| {
                PyxisError::Package(format!(
                    "native entrypoint `{}` is outside {}",
                    appinfo.main,
                    crate::config::APPS_ROOT
                ))
            })?;
            let meta = staged_main.metadata().map_err(|_| {
                PyxisError::Package(format!(
                    "native binary `{}` not present in staged tree",
                    appinfo.main
                ))
            })?;
            if meta.permissions().mode() & 0o111 == 0 {
                return Err(PyxisError::Package(format!(
                    "staged binary `{}` is not executable",
                    appinfo.main
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::APPS_ROOT;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A project directory under the system temp dir, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "pyxis-vroom-stage-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const ICON: &[u8] = b"\x89PNG\r\n\x1a\n";

    fn project(dir: &Path, extra: &str, id: &str, runtime: &str) -> Result<Project> {
        let body = if runtime == "web" {
            r#""runtime": "web", "entry": "index.html", "sdk": {"builder": "static"}, "publicDir": "public", "package": {"section": "applications", "priority": "optional", "architecture": "all"}"#
        } else {
            r#""runtime": "native", "buildDir": "build", "pdk": {"builder": "make", "binaryName": "demo"}, "package": {"section": "applications", "priority": "optional", "architecture": "x86_64"}"#
        };
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::write(dir.join("assets/icon.png"), ICON).unwrap();
        fs::write(
            dir.join("pyxis.json"),
            format!(
                r#"{{"id": "{id}", "title": "Demo", "vendor": "Example", "version": "1.0.0", "icon": "assets/icon.png", {body} {extra}}}"#
            ),
        )
        .unwrap();
        Project::load(dir)
    }

    fn top_level(pkg: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(pkg)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_web_app_stages_under_its_id_not_usr() {
        let tmp = Scratch::new();
        fs::create_dir_all(tmp.0.join("public")).unwrap();
        fs::write(tmp.0.join("public/index.html"), "<html></html>").unwrap();
        let p = project(&tmp.0, "", "org.example.demo", "web").unwrap();
        stage(&p).unwrap();
        let pkg = p.stage_pkg_dir();
        assert_eq!(top_level(&pkg), ["CONTROL", "org.example.demo"]);
        assert!(pkg.join("org.example.demo/appinfo.json").is_file());
        assert!(pkg.join("org.example.demo/index.html").is_file());
        assert_eq!(p.app_root(), format!("{APPS_ROOT}/org.example.demo"));
    }

    #[test]
    fn services_stage_in_the_app_root_and_are_enabled_by_that_path() {
        let tmp = Scratch::new();
        fs::create_dir_all(tmp.0.join("public")).unwrap();
        fs::write(tmp.0.join("public/index.html"), "x").unwrap();
        fs::write(tmp.0.join("demo.service"), "[Service]\nExecStart=/bin/true\n").unwrap();
        let p = project(
            &tmp.0,
            r#", "services": [{"name": "org.example.demo.svc", "unit": "demo.service"}]"#,
            "org.example.demo",
            "web",
        )
        .unwrap();
        stage(&p).unwrap();
        let pkg = p.stage_pkg_dir();
        assert_eq!(top_level(&pkg), ["CONTROL", "org.example.demo"]);
        assert!(pkg.join("org.example.demo/services/demo.service").is_file());
        let postinst = fs::read_to_string(pkg.join("CONTROL/postinst")).unwrap();
        assert!(
            postinst.contains("systemctl enable --now /var/lib/pyxis/apps/org.example.demo/services/demo.service"),
            "{postinst}"
        );
    }

    #[test]
    fn a_native_binary_stages_in_the_app_root() {
        let tmp = Scratch::new();
        fs::create_dir_all(tmp.0.join("build")).unwrap();
        fs::write(tmp.0.join("build/demo"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(tmp.0.join("build/demo"), fs::Permissions::from_mode(0o755)).unwrap();
        let p = project(&tmp.0, "", "org.example.native", "native").unwrap();
        let info = stage(&p).unwrap();
        assert_eq!(info.main, "/var/lib/pyxis/apps/org.example.native/bin/demo");
        let pkg = p.stage_pkg_dir();
        assert_eq!(top_level(&pkg), ["CONTROL", "org.example.native"]);
        assert!(pkg.join("org.example.native/bin/demo").is_file());
    }

    #[test]
    fn system_bin_is_refused_because_usr_is_read_only() {
        let tmp = Scratch::new();
        let err = project(
            &tmp.0,
            "",
            "org.example.native",
            "native",
        )
        .map(|_| ())
        .and_then(|_| {
            fs::write(
                tmp.0.join("pyxis.json"),
                fs::read_to_string(tmp.0.join("pyxis.json"))
                    .unwrap()
                    .replace(r#""binaryName": "demo""#, r#""binaryName": "demo", "installMode": "system-bin""#),
            )
            .unwrap();
            Project::load(&tmp.0).map(|_| ())
        })
        .unwrap_err();
        assert!(err.to_string().contains("system-bin"), "{err}");
    }

    #[test]
    fn the_id_var_is_reserved_for_opkg_state() {
        let tmp = Scratch::new();
        let err = project(&tmp.0, "", "var", "web").map(|_| ()).unwrap_err();
        assert!(err.to_string().contains("reserved"), "{err}");
    }

    #[test]
    fn a_stray_payload_path_is_rejected() {
        let tmp = Scratch::new();
        fs::create_dir_all(tmp.0.join("public")).unwrap();
        fs::write(tmp.0.join("public/index.html"), "x").unwrap();
        let p = project(&tmp.0, "", "org.example.demo", "web").unwrap();
        let info = stage(&p).unwrap();
        fs::create_dir_all(p.stage_pkg_dir().join("usr/bin")).unwrap();
        assert!(validate_stage(&p, &info).is_err());
    }
}
