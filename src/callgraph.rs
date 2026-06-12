use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::hash::{Hash, Hasher};

#[derive(Debug, Clone, Eq)]
pub struct MethodKey {
    pub class_name: String,
    pub name: String,
    pub descriptor: String,
}

impl PartialEq for MethodKey {
    fn eq(&self, other: &Self) -> bool {
        self.class_name == other.class_name
            && self.name == other.name
            && self.descriptor == other.descriptor
    }
}

impl Hash for MethodKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.class_name.hash(state);
        self.name.hash(state);
        self.descriptor.hash(state);
    }
}

impl MethodKey {
    pub fn display_signature(&self) -> String {
        format!("{}.{}{}", self.class_name, self.name, self.descriptor)
    }
}

impl fmt::Display for MethodKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.display_signature())
    }
}

pub struct CallGraph {
    edges: HashMap<MethodKey, HashSet<MethodKey>>,
}

impl CallGraph {
    pub fn new() -> Self {
        Self {
            edges: HashMap::new(),
        }
    }

    pub fn add_edge(&mut self, caller: MethodKey, callee: MethodKey) {
        self.edges.entry(caller).or_default().insert(callee);
    }

    pub fn reachable_from(&self, entry_points: &[MethodKey]) -> HashSet<MethodKey> {
        let mut reachable = HashSet::new();
        let mut queue = VecDeque::new();

        for entry in entry_points {
            if reachable.insert(entry.clone()) {
                queue.push_back(entry.clone());
            }
        }

        while let Some(current) = queue.pop_front() {
            if let Some(callees) = self.edges.get(&current) {
                for callee in callees {
                    if reachable.insert(callee.clone()) {
                        queue.push_back(callee.clone());
                    }
                }
            }
        }

        reachable
    }

    pub fn edges(&self) -> impl Iterator<Item = (&MethodKey, &HashSet<MethodKey>)> {
        self.edges.iter()
    }
}

impl Default for CallGraph {
    fn default() -> Self {
        Self::new()
    }
}
