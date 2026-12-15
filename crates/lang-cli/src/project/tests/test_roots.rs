use super::*;
use crate::project::{ProjectMode, load_project_sources};

#[test]
fn empty_dependency_table_and_mixed_root_still_select_the_root_project() {
    let directory = TestDirectory::new("empty-module-tables");
    let path = directory.path().join("project.toml");
    write_file(&directory.path().join("src/App.ko"), "fun app(): Unit {}");
    for (table, value) in [("dependencies", ""), ("workspace", "members = []")] {
        write_file(&path, format!("{}[{table}]\n{value}\n", manifest(&["src"])));
        let project = load_project_sources(&path, ProjectMode::Test).unwrap();
        assert_eq!(project.sources().len(), 1);
        assert_eq!(project.sources()[0].owner(), project.name());
    }
}

#[test]
fn test_roots_use_the_same_portable_paths_as_production() {
    let directory = TestDirectory::new("test-roots");
    let path = write_project_manifest(directory.path(), &["src"]);
    let base = manifest(&["src"]);
    fs::create_dir(directory.path().join("src")).unwrap();

    for extra in ["", "test-roots = []"] {
        write_file(&path, format!("{base}{extra}\n"));
        let source_set = load_project_sources(&path, ProjectMode::Test).unwrap();
        assert!(source_set.test_roots().is_empty());
        assert_eq!(source_set.roots().len(), 1);
    }
    for bad in ["1", "[1]", "[\"../escape\"]", "[\"tests\", \"tests\"]"] {
        write_file(&path, format!("{base}test-roots = {bad}\n"));
        assert!(parse_manifest(&path, &fs::read_to_string(&path).unwrap()).is_err());
    }
    for overlap in ["src", "SRC/nested"] {
        write_file(&path, format!("{base}test-roots = [{overlap:?}]\n"));
        assert!(matches!(
            load_project_source_set(&path),
            Err(ProjectLoadError::OverlappingSourceRoots { .. })
        ));
    }
}

#[cfg(unix)]
#[test]
fn test_load_checks_the_directory_chain_and_shares_physical_file_identity_across_roles() {
    let directory = TestDirectory::new("test-role-safety");
    let path = directory.path().join("project.toml");
    let base = manifest(&["src"]);
    write_file(&path, format!("{base}test-roots = [\"suite/tests\"]\n"));
    let original = directory.path().join("src/App.ko");
    write_file(&original, "fun app(): Unit {}");
    let alias = directory.path().join("suite");
    std::os::unix::fs::symlink(directory.path().join("src"), &alias).unwrap();
    assert!(load_project_source_set(&path).is_ok());
    assert!(matches!(
        load_project_sources(&path, ProjectMode::Test),
        Err(ProjectLoadError::SymlinkSourceRoot { .. })
    ));
    fs::remove_file(alias).unwrap();
    let tests = directory.path().join("suite/tests");
    fs::create_dir_all(&tests).unwrap();
    fs::hard_link(original, tests.join("Alias.ko")).unwrap();
    assert!(matches!(
        load_project_sources(&path, ProjectMode::Test),
        Err(ProjectLoadError::DuplicatePhysicalSource { .. })
    ));
}

#[cfg(unix)]
#[test]
fn unreadable_tests_only_fail_test_mode() {
    use std::os::unix::fs::PermissionsExt;
    let directory = TestDirectory::new("test-permission");
    let path = directory.path().join("project.toml");
    write_file(
        &path,
        format!("{}test-roots = [\"tests\"]\n", manifest(&["src"])),
    );
    fs::create_dir(directory.path().join("src")).unwrap();
    let test = directory.path().join("tests/Denied.ko");
    write_file(&test, "fun testDenied(): Unit {}");
    let original = fs::metadata(&test).unwrap().permissions();
    fs::set_permissions(&test, fs::Permissions::from_mode(0o000)).unwrap();
    let production = load_project_source_set(&path);
    let combined = load_project_sources(&path, ProjectMode::Test);
    fs::set_permissions(&test, original).unwrap();
    assert!(production.is_ok());
    assert!(matches!(
        combined,
        Err(ProjectLoadError::Io {
            operation: IoOperation::ReadSource,
            ..
        })
    ));
}
