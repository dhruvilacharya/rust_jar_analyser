use classy::{diff_jars, write_jar_diff_report, JarDiffFormat};
use std::fs::File;

#[test]
fn diff_jardiff_fixture_jars() -> std::io::Result<()> {
    let old = File::open("testdata/jardiff/jardiff-v1.jar")?;
    let new = File::open("testdata/jardiff/jardiff-v2.jar")?;
    let result = diff_jars(
        old,
        new,
        "testdata/jardiff/jardiff-v1.jar",
        "testdata/jardiff/jardiff-v2.jar",
    )?;

    assert!(result
        .added_classes
        .contains(&"jardiff/NewClass".to_owned()));
    assert!(result
        .removed_classes
        .contains(&"jardiff/Removed".to_owned()));
    assert_eq!(result.modified_classes.len(), 1);
    assert_eq!(result.modified_classes[0].class_name, "jardiff/Helper");

    let helper = &result.modified_classes[0];
    assert!(helper.added_fields.iter().any(|f| f.name == "version"));
    assert!(helper.removed_methods.iter().any(|m| m.name == "dead"));
    assert!(helper.added_methods.iter().any(|m| m.name == "newMethod"));

    let used_change = helper
        .changed_methods
        .iter()
        .find(|m| m.key.name == "used")
        .expect("used method should be changed");
    assert_ne!(used_change.old_access_flags, used_change.new_access_flags);
    assert!(used_change.bytecode_changed);

    Ok(())
}

#[test]
fn diff_jardiff_writes_text_report() -> std::io::Result<()> {
    let old = File::open("testdata/jardiff/jardiff-v1.jar")?;
    let new = File::open("testdata/jardiff/jardiff-v2.jar")?;
    let result = diff_jars(old, new, "jardiff-v1.jar", "jardiff-v2.jar")?;

    let tmp = tempdir::TempDir::new("classy-jardiff")?;
    let report_path = tmp.path().join("diff-report.txt");
    write_jar_diff_report(&result, Some(&report_path), JarDiffFormat::Text)?;

    let report = std::fs::read_to_string(report_path)?;
    assert!(report.contains("jardiff/NewClass"));
    assert!(report.contains("jardiff/Removed"));
    assert!(report.contains("jardiff/Helper"));
    assert!(report.contains("jardiff/Helper.dead()V"));
    assert!(report.contains("jardiff/Helper.newMethod()V"));
    assert!(report.contains("bytecode: changed"));

    Ok(())
}

#[test]
fn diff_jardiff_writes_json_report() -> std::io::Result<()> {
    let old = File::open("testdata/jardiff/jardiff-v1.jar")?;
    let new = File::open("testdata/jardiff/jardiff-v2.jar")?;
    let result = diff_jars(old, new, "jardiff-v1.jar", "jardiff-v2.jar")?;

    let tmp = tempdir::TempDir::new("classy-jardiff-json")?;
    let report_path = tmp.path().join("diff-report.json");
    write_jar_diff_report(&result, Some(&report_path), JarDiffFormat::Json)?;

    let report = std::fs::read_to_string(report_path)?;
    assert!(report.contains("\"jardiff/NewClass\""));
    assert!(report.contains("\"bytecode_changed\": true"));

    Ok(())
}
