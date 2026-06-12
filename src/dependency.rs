use crate::bytecode::extract_invoked_methods;
use crate::jar_diff::load_jar_classes;
use crate::{Attribute, ClassFile, MethodInfo, read_class};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Seek};
use std::{fs::File, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DependencyKind {
    Invoke,
    Extends,
    Implements,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct ClassDependencyEdge {
    pub from: String,
    pub to: String,
    pub kind: DependencyKind,
}

#[derive(Debug, Serialize)]
pub struct ClassDependencyResult {
    pub source: String,
    pub classes: Vec<String>,
    pub external_classes: Vec<String>,
    pub edges: Vec<ClassDependencyEdge>,
    pub cycles: Vec<Vec<String>>,
}

pub fn analyze_jar_dependencies(
    reader: impl Read + Seek,
    source: &str,
) -> io::Result<ClassDependencyResult> {
    let classes = load_jar_classes(reader)?;
    analyze_classes_dependencies(classes, source)
}

pub fn analyze_class_dependencies(
    class: ClassFile,
    class_path: &str,
) -> io::Result<ClassDependencyResult> {
    let name = class.class_internal_name()?;
    let mut classes = HashMap::new();
    classes.insert(name, class);
    analyze_classes_dependencies(classes, class_path)
}

pub fn analyze_input_dependencies(input: &Path) -> io::Result<ClassDependencyResult> {
    let source = input.display().to_string();
    if input.extension().and_then(|s| s.to_str()) == Some("jar") {
        let f = File::open(input)?;
        analyze_jar_dependencies(f, &source)
    } else {
        let f = File::open(input)?;
        let class = read_class(f)?;
        analyze_class_dependencies(class, &source)
    }
}

fn analyze_classes_dependencies(
    classes: HashMap<String, ClassFile>,
    source: &str,
) -> io::Result<ClassDependencyResult> {
    let internal: HashSet<String> = classes.keys().cloned().collect();
    let mut edge_set = HashSet::new();
    let mut external_classes = HashSet::new();

    for (class_name, class) in &classes {
        if let Some(super_name) = class.resolve_class_ref(class.super_class)? {
            if super_name != "java/lang/Object" {
                add_edge(
                    &mut edge_set,
                    &internal,
                    &mut external_classes,
                    class_name,
                    &super_name,
                    DependencyKind::Extends,
                );
            }
        }

        for interface_index in &class.interfaces {
            if let Some(interface_name) = class.resolve_class_ref(*interface_index)? {
                add_edge(
                    &mut edge_set,
                    &internal,
                    &mut external_classes,
                    class_name,
                    &interface_name,
                    DependencyKind::Implements,
                );
            }
        }

        for method in &class.method_info {
            if let Some(code) = method_code(method) {
                let caller = class.method_key(method)?;
                for callee in extract_invoked_methods(class, code)? {
                    if caller.class_name == callee.class_name && caller.class_name == *class_name {
                        // same-class invoke still creates a self dependency at class level
                    }
                    add_edge(
                        &mut edge_set,
                        &internal,
                        &mut external_classes,
                        &caller.class_name,
                        &callee.class_name,
                        DependencyKind::Invoke,
                    );
                }
            }
        }
    }

    let mut edges: Vec<ClassDependencyEdge> = edge_set.into_iter().collect();
    edges.sort_by(|a, b| (&a.from, &a.to, a.kind).cmp(&(&b.from, &b.to, b.kind)));

    let cycles = find_cycles(&internal, &edges);

    let mut class_list: Vec<String> = internal.into_iter().collect();
    class_list.sort();

    let mut external_list: Vec<String> = external_classes.into_iter().collect();
    external_list.sort();

    Ok(ClassDependencyResult {
        source: source.to_owned(),
        classes: class_list,
        external_classes: external_list,
        edges,
        cycles,
    })
}

fn add_edge(
    edges: &mut HashSet<ClassDependencyEdge>,
    internal: &HashSet<String>,
    external_classes: &mut HashSet<String>,
    from: &str,
    to: &str,
    kind: DependencyKind,
) {
    if !internal.contains(to) {
        external_classes.insert(to.to_owned());
    }
    edges.insert(ClassDependencyEdge {
        from: from.to_owned(),
        to: to.to_owned(),
        kind,
    });
}

fn method_code(method: &MethodInfo) -> Option<&[u8]> {
    method.attributes.iter().find_map(|attr| match attr {
        Attribute::Code { code, .. } => Some(code.as_slice()),
        _ => None,
    })
}

fn find_cycles(internal: &HashSet<String>, edges: &[ClassDependencyEdge]) -> Vec<Vec<String>> {
    let mut adjacency: HashMap<String, Vec<String>> = HashMap::new();
    for class in internal {
        adjacency.entry(class.clone()).or_default();
    }

    for edge in edges {
        if internal.contains(&edge.from) && internal.contains(&edge.to) {
            adjacency
                .entry(edge.from.clone())
                .or_default()
                .push(edge.to.clone());
        }
    }

    for neighbors in adjacency.values_mut() {
        neighbors.sort();
        neighbors.dedup();
    }

    let sccs = tarjan_scc(&adjacency);
    let mut cycles = Vec::new();

    for scc in sccs {
        if scc.len() > 1 {
            cycles.push(sort_cycle(&scc, &adjacency));
            continue;
        }

        let node = &scc[0];
        if adjacency
            .get(node)
            .map(|neighbors| neighbors.contains(node))
            .unwrap_or(false)
        {
            cycles.push(vec![node.clone()]);
        }
    }

    cycles.sort_by(|a, b| a.join("\0").cmp(&b.join("\0")));
    cycles
}

fn sort_cycle(scc: &[String], adjacency: &HashMap<String, Vec<String>>) -> Vec<String> {
    let scc_set: HashSet<&str> = scc.iter().map(String::as_str).collect();
    let start = scc.iter().min().cloned().unwrap_or_default();

    let mut ordered = vec![start.clone()];
    let mut current = start;

    while ordered.len() < scc.len() {
        let next = adjacency
            .get(&current)
            .into_iter()
            .flatten()
            .filter(|neighbor| scc_set.contains(neighbor.as_str()))
            .filter(|neighbor| !ordered.contains(neighbor))
            .min()
            .cloned();

        let Some(next) = next else {
            break;
        };
        ordered.push(next.clone());
        current = next;
    }

    for class in scc {
        if !ordered.contains(class) {
            ordered.push(class.clone());
        }
    }

    ordered
}

fn tarjan_scc(adjacency: &HashMap<String, Vec<String>>) -> Vec<Vec<String>> {
    let mut index = 0usize;
    let mut stack: Vec<String> = Vec::new();
    let mut on_stack: HashSet<String> = HashSet::new();
    let mut indices: HashMap<String, usize> = HashMap::new();
    let mut lowlinks: HashMap<String, usize> = HashMap::new();
    let mut sccs: Vec<Vec<String>> = Vec::new();

    for node in adjacency.keys() {
        if !indices.contains_key(node) {
            strongconnect(
                node,
                adjacency,
                &mut index,
                &mut stack,
                &mut on_stack,
                &mut indices,
                &mut lowlinks,
                &mut sccs,
            );
        }
    }

    sccs
}

fn strongconnect(
    node: &str,
    adjacency: &HashMap<String, Vec<String>>,
    index: &mut usize,
    stack: &mut Vec<String>,
    on_stack: &mut HashSet<String>,
    indices: &mut HashMap<String, usize>,
    lowlinks: &mut HashMap<String, usize>,
    sccs: &mut Vec<Vec<String>>,
) {
    indices.insert(node.to_owned(), *index);
    lowlinks.insert(node.to_owned(), *index);
    *index += 1;
    stack.push(node.to_owned());
    on_stack.insert(node.to_owned());

    if let Some(neighbors) = adjacency.get(node) {
        for neighbor in neighbors {
            if !indices.contains_key(neighbor) {
                strongconnect(
                    neighbor,
                    adjacency,
                    index,
                    stack,
                    on_stack,
                    indices,
                    lowlinks,
                    sccs,
                );
                let neighbor_lowlink = lowlinks[neighbor];
                let node_lowlink = lowlinks.get_mut(node).expect("node in lowlinks");
                *node_lowlink = (*node_lowlink).min(neighbor_lowlink);
            } else if on_stack.contains(neighbor) {
                let neighbor_index = indices[neighbor];
                let node_lowlink = lowlinks.get_mut(node).expect("node in lowlinks");
                *node_lowlink = (*node_lowlink).min(neighbor_index);
            }
        }
    }

    if lowlinks[node] == indices[node] {
        let mut scc = Vec::new();
        loop {
            let w = stack.pop().expect("non-empty stack for scc");
            on_stack.remove(&w);
            scc.push(w.clone());
            if w == node {
                break;
            }
        }
        scc.sort();
        sccs.push(scc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    #[test]
    fn test_tarjan_finds_two_node_cycle() {
        let mut adjacency = HashMap::new();
        adjacency.insert("A".to_owned(), vec!["B".to_owned()]);
        adjacency.insert("B".to_owned(), vec!["A".to_owned()]);
        adjacency.insert("C".to_owned(), vec!["A".to_owned()]);

        let sccs = tarjan_scc(&adjacency);
        let multi = sccs.iter().filter(|scc| scc.len() > 1).count();
        assert_eq!(multi, 1);
    }

    #[test]
    fn test_find_cycles_detects_self_loop() {
        let internal: HashSet<String> = ["A".to_owned()].into_iter().collect();
        let edges = vec![ClassDependencyEdge {
            from: "A".to_owned(),
            to: "A".to_owned(),
            kind: DependencyKind::Invoke,
        }];

        let cycles = find_cycles(&internal, &edges);
        assert_eq!(cycles, vec![vec!["A".to_owned()]]);
    }

    #[test]
    fn test_analyze_cyclic_fixture_jar() -> io::Result<()> {
        let f = File::open("testdata/cyclic-test.jar")?;
        let result = analyze_jar_dependencies(f, "testdata/cyclic-test.jar")?;

        assert!(result
            .classes
            .contains(&"cyclic/CycleA".to_owned()));
        assert!(result
            .classes
            .contains(&"cyclic/CycleB".to_owned()));
        assert_eq!(result.cycles.len(), 1);
        assert!(result.cycles[0].contains(&"cyclic/CycleA".to_owned()));
        assert!(result.cycles[0].contains(&"cyclic/CycleB".to_owned()));
        Ok(())
    }

    #[test]
    fn test_analyze_deadcode_fixture_has_no_cycles() -> io::Result<()> {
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
}
