use crate::bytecode::extract_invoked_methods;
use crate::callgraph::{CallGraph, MethodKey};
use crate::{
    write_analyzed, ACC_PUBLIC, ACC_STATIC, Attribute, ClassFile, MethodInfo, read_class,
};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::{fs, io::Read, io::Seek};

#[derive(Debug, Clone)]
pub struct EntryPointConfig {
    pub include_main: bool,
    pub include_clinit: bool,
    pub include_public: bool,
    pub method_patterns: Vec<Regex>,
    pub class_patterns: Vec<Regex>,
}

impl Default for EntryPointConfig {
    fn default() -> Self {
        Self {
            include_main: true,
            include_clinit: false,
            include_public: false,
            method_patterns: Vec::new(),
            class_patterns: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub struct DeadCodeResult {
    pub source: String,
    pub all_methods: HashSet<MethodKey>,
    pub reachable: HashSet<MethodKey>,
    pub dead: HashSet<MethodKey>,
    pub entry_points: Vec<MethodKey>,
    pub edges: Vec<(MethodKey, MethodKey)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFormat {
    Text,
    Json,
}

struct IndexedClass {
    class: ClassFile,
}

pub fn analyze_jar(
    reader: impl Read + Seek,
    config: &EntryPointConfig,
    source: &str,
) -> io::Result<DeadCodeResult> {
    let mut zip = zip::ZipArchive::new(reader)?;
    let mut classes = Vec::new();

    for i in 0..zip.len() {
        let mut file = zip.by_index(i)?;
        if file.name().ends_with(".class") {
            let class = read_class(&mut file)?;
            classes.push(IndexedClass { class });
        }
    }

    analyze_classes(classes, config, source)
}

pub fn analyze_class_file(
    class: ClassFile,
    class_path: &str,
    config: &EntryPointConfig,
) -> io::Result<DeadCodeResult> {
    analyze_classes(vec![IndexedClass { class }], config, class_path)
}

fn analyze_classes(
    classes: Vec<IndexedClass>,
    config: &EntryPointConfig,
    source: &str,
) -> io::Result<DeadCodeResult> {
    let mut all_methods = HashSet::new();
    let mut method_locations: HashMap<MethodKey, (&ClassFile, &MethodInfo)> = HashMap::new();
    let mut call_graph = CallGraph::new();
    let mut edges = Vec::new();

    for indexed in &classes {
        let class = &indexed.class;
        for method in &class.method_info {
            let key = class.method_key(method)?;
            method_locations.insert(key.clone(), (class, method));
            all_methods.insert(key);
        }
    }

    for indexed in &classes {
        let class = &indexed.class;
        for method in &class.method_info {
            let caller = class.method_key(method)?;
            if let Some(code) = method_code(method) {
                for callee in extract_invoked_methods(class, code)? {
                    edges.push((caller.clone(), callee.clone()));
                    if all_methods.contains(&callee) {
                        call_graph.add_edge(caller.clone(), callee);
                    }
                }
            }
        }
    }

    let entry_points = find_entry_points(&method_locations, config)?;
    let reachable = call_graph.reachable_from(&entry_points);
    let dead = all_methods
        .difference(&reachable)
        .cloned()
        .collect::<HashSet<_>>();

    Ok(DeadCodeResult {
        source: source.to_owned(),
        all_methods,
        reachable,
        dead,
        entry_points,
        edges,
    })
}

fn method_code(method: &MethodInfo) -> Option<&[u8]> {
    method.attributes.iter().find_map(|attr| match attr {
        Attribute::Code { code, .. } => Some(code.as_slice()),
        _ => None,
    })
}

fn find_entry_points<'a>(
    method_locations: &HashMap<MethodKey, (&'a ClassFile, &'a MethodInfo)>,
    config: &EntryPointConfig,
) -> io::Result<Vec<MethodKey>> {
    let mut entry_points = Vec::new();
    let mut seen = HashSet::new();

    for (key, (class, method)) in method_locations {
        if !is_entry_point(class, method, key, config)? {
            continue;
        }
        if seen.insert(key.clone()) {
            entry_points.push(key.clone());
        }
    }

    entry_points.sort_by(|a, b| a.display_signature().cmp(&b.display_signature()));
    Ok(entry_points)
}

fn is_entry_point(
    class: &ClassFile,
    method: &MethodInfo,
    key: &MethodKey,
    config: &EntryPointConfig,
) -> io::Result<bool> {
    if config.include_main
        && key.name == "main"
        && key.descriptor == "([Ljava/lang/String;)V"
        && method.access_flags & ACC_PUBLIC != 0
        && method.access_flags & ACC_STATIC != 0
    {
        return Ok(true);
    }

    if config.include_clinit && key.name == "<clinit>" && key.descriptor == "()V" {
        return Ok(true);
    }

    if config.include_public && method.access_flags & ACC_PUBLIC != 0 {
        return Ok(true);
    }

    for pattern in &config.class_patterns {
        if pattern.is_match(&key.class_name) {
            return Ok(true);
        }
    }

    let signature = key.display_signature();
    let short_signature = format!("{}#{}", key.class_name, key.name);
    for pattern in &config.method_patterns {
        if pattern.is_match(&key.class_name)
            || pattern.is_match(&key.name)
            || pattern.is_match(&signature)
            || pattern.is_match(&short_signature)
        {
            return Ok(true);
        }
    }

    let _ = class;
    Ok(false)
}

pub fn write_dead_code_report(
    result: &DeadCodeResult,
    path: &Path,
    format: ReportFormat,
) -> io::Result<()> {
    let mut file = File::create(path)?;
    match format {
        ReportFormat::Text => write_text_report(result, &mut file),
        ReportFormat::Json => write_json_report(result, &mut file),
    }
}

fn write_text_report(result: &DeadCodeResult, file: &mut File) -> io::Result<()> {
    writeln!(file, "Analyzed: {}", result.source)?;
    writeln!(file, "Entry points ({}):", result.entry_points.len())?;
    for entry in &result.entry_points {
        writeln!(file, "  {}", entry.display_signature())?;
    }
    writeln!(file)?;
    writeln!(file, "Total methods: {}", result.all_methods.len())?;
    writeln!(file, "Reachable: {}", result.reachable.len())?;
    writeln!(file, "Dead: {}", result.dead.len())?;
    writeln!(file)?;
    writeln!(file, "Limitations:")?;
    writeln!(
        file,
        "  - Reflection, JNI, and framework callbacks require --entry-pattern."
    )?;
    writeln!(
        file,
        "  - invokevirtual resolves declared receiver types, not all overrides."
    )?;
    writeln!(
        file,
        "  - invokedynamic edges are conservative and may hide some dead methods."
    )?;
    writeln!(file)?;
    writeln!(file, "DEAD METHODS:")?;

    let mut dead_methods = result.dead.iter().collect::<Vec<_>>();
    dead_methods.sort_by_key(|m| m.display_signature());
    for method in dead_methods {
        writeln!(file, "  {}", method.display_signature())?;
    }
    Ok(())
}

fn write_json_report(result: &DeadCodeResult, file: &mut File) -> io::Result<()> {
    let mut dead_methods = result.dead.iter().collect::<Vec<_>>();
    dead_methods.sort_by_key(|m| m.display_signature());
    let mut entry_points = result.entry_points.clone();
    entry_points.sort_by_key(|m| m.display_signature());

    writeln!(file, "{{")?;
    writeln!(file, "  \"source\": {:?},", result.source)?;
    writeln!(file, "  \"total_methods\": {},", result.all_methods.len())?;
    writeln!(file, "  \"reachable\": {},", result.reachable.len())?;
    writeln!(file, "  \"dead_count\": {},", result.dead.len())?;
    writeln!(file, "  \"entry_points\": [")?;
    for (i, entry) in entry_points.iter().enumerate() {
        let comma = if i + 1 == entry_points.len() { "" } else { "," };
        writeln!(file, "    {:?}{comma}", entry.display_signature())?;
    }
    writeln!(file, "  ],")?;
    writeln!(file, "  \"dead_methods\": [")?;
    for (i, method) in dead_methods.iter().enumerate() {
        let comma = if i + 1 == dead_methods.len() { "" } else { "," };
        writeln!(file, "    {:?}{comma}", method.display_signature())?;
    }
    writeln!(file, "  ]")?;
    writeln!(file, "}}")?;
    Ok(())
}

pub fn decompile_jar_with_dead_code(
    reader: impl Read + Seek,
    output: &Path,
    result: &DeadCodeResult,
    verbose: bool,
) -> zip::result::ZipResult<()> {
    let mut zip = zip::ZipArchive::new(reader)?;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i)?;
        if file.name().ends_with(".class") {
            let class = read_class(&mut file)?;

            let mut output_path = PathBuf::from(output);
            for path in file.name().split('/') {
                output_path.push(path);
                if !path.ends_with(".class") {
                    fs::create_dir_all(&output_path)?;
                }
            }
            if verbose {
                println!(
                    "Decompiling {} to {} ...",
                    file.name(),
                    output_path.display()
                );
            }
            write_analyzed(&class, &output_path, Some(&result.dead))?;
        }
    }
    Ok(())
}

pub fn decompile_class_with_dead_code(
    class: &ClassFile,
    path: &PathBuf,
    result: &DeadCodeResult,
) -> io::Result<()> {
    write_analyzed(class, path, Some(&result.dead))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    #[test]
    fn test_analyze_deadcode_fixture_jar() -> io::Result<()> {
        let f = File::open("testdata/deadcode-test.jar")?;
        let config = EntryPointConfig::default();
        let result = analyze_jar(f, &config, "testdata/deadcode-test.jar")?;

        assert!(result
            .entry_points
            .iter()
            .any(|m| m.name == "main" && m.class_name == "deadcode/App"));
        assert!(result
            .reachable
            .iter()
            .any(|m| m.name == "used" && m.class_name == "deadcode/Helper"));
        assert!(result
            .dead
            .iter()
            .any(|m| m.name == "dead" && m.class_name == "deadcode/Helper"));
        assert!(!result.dead.iter().any(|m| m.name == "main"));
        Ok(())
    }

    #[test]
    fn test_write_analyzed_marks_dead_methods() -> io::Result<()> {
        let f = File::open("testdata/deadcode/deadcode/Helper.class")?;
        let class = read_class(f)?;
        let app_f = File::open("testdata/deadcode-test.jar")?;
        let result = analyze_jar(app_f, &EntryPointConfig::default(), "testdata/deadcode-test.jar")?;

        let tmp = tempdir::TempDir::new("classy-dead")?;
        let path = tmp.path().join("Helper.class");
        write_analyzed(&class, &path, Some(&result.dead))?;
        let output = fs::read_to_string(path)?;
        assert!(output.contains("// DEAD: not reachable from entry points"));
        Ok(())
    }
}
