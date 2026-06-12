use classy::{
    analyze_jar, decompile_jar_with_dead_code, write_dead_code_report, EntryPointConfig,
    ReportFormat,
};
use std::fs::{self, File};

#[test]
fn detect_dead_code_in_fixture_jar() -> std::io::Result<()> {
    let f = File::open("testdata/deadcode-test.jar")?;
    let config = EntryPointConfig::default();
    let result = analyze_jar(f, &config, "testdata/deadcode-test.jar")?;

    assert!(result.dead.iter().any(|m| m.name == "dead"));
    assert!(!result.dead.iter().any(|m| m.name == "used"));
    assert!(!result.dead.iter().any(|m| m.name == "main"));
    Ok(())
}

#[test]
fn detect_dead_code_writes_report_and_decompile_output() -> std::io::Result<()> {
    let jar = File::open("testdata/deadcode-test.jar")?;
    let config = EntryPointConfig::default();
    let result = analyze_jar(jar, &config, "testdata/deadcode-test.jar")?;

    let tmp = tempdir::TempDir::new("classy-dead-integration")?;
    let report_path = tmp.path().join("dead-code-report.txt");
    write_dead_code_report(&result, &report_path, ReportFormat::Text)?;
    let report = fs::read_to_string(report_path)?;
    assert!(report.contains("deadcode/Helper.dead"));
    assert!(report.contains("Dead:"));

    let jar = File::open("testdata/deadcode-test.jar")?;
    decompile_jar_with_dead_code(jar, tmp.path(), &result, false)?;
    let helper_output = fs::read_to_string(tmp.path().join("deadcode/Helper.class"))?;
    assert!(helper_output.contains("// DEAD: not reachable from entry points"));
    Ok(())
}
