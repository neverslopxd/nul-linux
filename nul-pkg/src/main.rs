use std::env;
use std::fs::{self, File};
use std::path::Path;
use std::process::Command;
use tar::Archive;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        println!("usage: nul-pkg <install|remove|build> <pkg>");
        return;
    }
    let root = match env::var("NUL_ROOT") {
        Ok(val) => val,
        Err(_) => String::from("/"),
    };
    let db_dir = format!("{}/var/db/nul-pkg", root);
    if let Err(e) = fs::create_dir_all(&db_dir) {
        println!("failed to create db dir {}: {}", db_dir, e);
        std::process::exit(1);
    }

    match args[1].as_str() {
        "install" => {
            let target = &args[2];
            if target.ends_with(".tar") {
                install_tar(target, &root, &db_dir);
            } else {
                let tar_path = build_pkg(target);
                install_tar(&tar_path, &root, &db_dir);
            }
        }

        "remove" => {
            let db_path = format!("{}/{}.files", db_dir, &args[2]);
            let content = fs::read_to_string(&db_path).expect("package not found in db");
            for line in content.lines().rev() {
                let full_path = format!("{}/{}", root, line);
                let _ = fs::remove_file(&full_path);
                let _ = fs::remove_dir(&full_path);
            }
            fs::remove_file(&db_path).expect("failed to delete the record from the db");
            println!("package {} delete", &args[2]);
        }

        "build" => {
            build_pkg(&args[2]);
        }

        _ => println!("unknown command: {}", args[1]),
    }
}

fn install_tar(tar_path: &str, root: &str, db_dir: &str) {
    let file = File::open(tar_path).expect("failed to open the archive");
    let mut archive = Archive::new(file);
    let mut installed_files: Vec<String> = Vec::new();
    for entry in archive.entries().expect("failed read archive") {
        let mut file_entry = entry.expect("corrupted file in the archive");
        let path = file_entry.path().unwrap().to_string_lossy().to_string();
        file_entry.unpack_in(root).expect("failed extract");
        installed_files.push(path);
    }
    let pkg_name = Path::new(tar_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(tar_path);
    let db_path = format!("{}/{}.files", db_dir, pkg_name);
    fs::write(&db_path, installed_files.join("\n")).expect("db write error");
    println!("installed files: {}", installed_files.len());
}

fn build_pkg(pkg_name: &str) -> String {
    let pkgbuild_path = format!("/etc/nulpkg/pkgbuilds/{}.pkgbuild", pkg_name);
    let src_dir = format!("/tmp/nul-build/{}/build", pkg_name);
    let pkg_dir = format!("/tmp/nul-build/{}/pkg", pkg_name);
    let _ = fs::remove_dir_all(format!("/tmp/nul-build/{}", pkg_name));
    if let Err(e) = fs::create_dir_all(&src_dir) {
        println!("failed create {}: {}", src_dir, e);
        std::process::exit(1);
    }
    if let Err(e) = fs::create_dir_all(&pkg_dir) {
        println!("failed create {}: {}", pkg_dir, e);
        std::process::exit(1);
    }
    let out = match Command::new("sh")
        .args([
            "-c",
            ". \"$1\" && printf '%s' \"$source\"",
            "_",
            &pkgbuild_path,
        ])
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => {
            println!("failed read pkgbuild: {}", pkgbuild_path);
            std::process::exit(1);
        }
    };
    let url = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let dl_status = Command::new("curl")
        .args(["-fL", &url, "-o", "source.tar.gz"])
        .current_dir(&src_dir)
        .status();
    match dl_status {
        Ok(s) if s.success() => {}
        _ => {
            println!("error download archive");
            std::process::exit(1);
        }
    }
    let tar_status = Command::new("tar")
        .args(["-xf", "source.tar.gz", "--strip-components=1"])
        .current_dir(&src_dir)
        .status();
    match tar_status {
        Ok(t) if t.success() => {}
        _ => {
            println!("failed extract archive");
            std::process::exit(1);
        }
    }
    let build_status = Command::new("sh")
        .args([
            "-c",
            ". \"$1\" && build \"$2\"",
            "_",
            &pkgbuild_path,
            &pkg_dir,
        ])
        .current_dir(&src_dir)
        .status();
    match build_status {
        Ok(q) if q.success() => {}
        _ => {
            println!("failed build");
            std::process::exit(1);
        }
    }
    let tar_out = format!("/tmp/nul-build/{}.tar", pkg_name);
    let pack_status = Command::new("tar")
        .args(["-cf", &tar_out, "-C", &pkg_dir, "."])
        .status();
    match pack_status {
        Ok(p) if p.success() => {
            println!("built: {}", tar_out);
            tar_out
        }
        _ => {
            println!("failed pack tar");
            std::process::exit(1);
        }
    }
}
