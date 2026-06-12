use classy::{analyze_jar_dependencies, DependencyKind};
use std::fs::File;
use std::io;

#[test]
fn cyclic_fixture_reports_cycle_between_a_and_b() -> io::Result<()> {
    let f = File::open("testdata/cyclic-test.jar")?;
    let result = analyze_jar_dependencies(f, "testdata/cyclic-test.jar")?;

    assert!(result.classes.contains(&"cyclic/CycleA".to_owned()));
    assert!(result.classes.contains(&"cyclic/CycleB".to_owned()));
    assert_eq!(result.cycles.len(), 1);
    assert!(result.cycles[0].contains(&"cyclic/CycleA".to_owned()));
    assert!(result.cycles[0].contains(&"cyclic/CycleB".to_owned()));

    assert!(result.edges.iter().any(|edge| {
        edge.from == "cyclic/CycleA"
            && edge.to == "cyclic/CycleB"
            && edge.kind == DependencyKind::Invoke
    }));
    assert!(result.edges.iter().any(|edge| {
        edge.from == "cyclic/CycleB"
            && edge.to == "cyclic/CycleA"
            && edge.kind == DependencyKind::Invoke
    }));

    Ok(())
}

#[test]
fn cyclic_fixture_includes_structural_edges() -> io::Result<()> {
    let f = File::open("testdata/cyclic-test.jar")?;
    let result = analyze_jar_dependencies(f, "testdata/cyclic-test.jar")?;

    assert!(result.edges.iter().any(|edge| {
        edge.from == "cyclic/TaskRunner"
            && edge.to == "cyclic/BaseTask"
            && edge.kind == DependencyKind::Extends
    }));
    assert!(result.edges.iter().any(|edge| {
        edge.from == "cyclic/TaskRunner"
            && edge.to == "cyclic/RunnableTask"
            && edge.kind == DependencyKind::Implements
    }));

    Ok(())
}

#[test]
fn deadcode_fixture_is_acyclic() -> io::Result<()> {
    let f = File::open("testdata/deadcode-test.jar")?;
    let result = analyze_jar_dependencies(f, "testdata/deadcode-test.jar")?;

    assert!(result.cycles.is_empty());
    assert!(result.edges.iter().any(|edge| {
        edge.from == "deadcode/App"
            && edge.to == "deadcode/Helper"
            && edge.kind == DependencyKind::Invoke
    }));

    Ok(())
}

#[test]
fn dependency_result_serializes_to_json() -> io::Result<()> {
    let f = File::open("testdata/deadcode-test.jar")?;
    let result = analyze_jar_dependencies(f, "testdata/deadcode-test.jar")?;
    let json = serde_json::to_string(&result).expect("serialize dependency result");

    assert!(json.contains("\"source\""));
    assert!(json.contains("deadcode/App"));
    assert!(json.contains("\"invoke\""));
    assert_eq!(result.classes.len(), 2);

    Ok(())
}
