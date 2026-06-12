use crate::bytecode::method_body_fingerprint;
use crate::callgraph::MethodKey;
use crate::{ACC_STATIC, ClassFile, FieldInfo, MethodInfo, read_class};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::Path;

#[derive(Debug, Clone, Eq)]
pub struct FieldKey {
    pub class_name: String,
    pub name: String,
    pub descriptor: String,
}

impl PartialEq for FieldKey {
    fn eq(&self, other: &Self) -> bool {
        self.class_name == other.class_name
            && self.name == other.name
            && self.descriptor == other.descriptor
    }
}

impl Hash for FieldKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.class_name.hash(state);
        self.name.hash(state);
        self.descriptor.hash(state);
    }
}

impl fmt::Display for FieldKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}:{}", self.class_name, self.name, self.descriptor)
    }
}

#[derive(Debug, Clone)]
pub struct FieldChange {
    pub key: FieldKey,
    pub old_access_flags: u16,
    pub new_access_flags: u16,
}

#[derive(Debug, Clone)]
pub struct MethodChange {
    pub key: MethodKey,
    pub old_access_flags: u16,
    pub new_access_flags: u16,
    pub bytecode_changed: bool,
}

#[derive(Debug, Clone)]
pub struct ClassDiff {
    pub class_name: String,
    pub old_access_flags: Option<u16>,
    pub new_access_flags: Option<u16>,
    pub old_major_version: Option<u16>,
    pub new_major_version: Option<u16>,
    pub old_minor_version: Option<u16>,
    pub new_minor_version: Option<u16>,
    pub added_fields: Vec<FieldKey>,
    pub removed_fields: Vec<FieldKey>,
    pub changed_fields: Vec<FieldChange>,
    pub added_methods: Vec<MethodKey>,
    pub removed_methods: Vec<MethodKey>,
    pub changed_methods: Vec<MethodChange>,
}

impl ClassDiff {
    pub fn is_empty(&self) -> bool {
        self.old_access_flags == self.new_access_flags
            && self.old_major_version == self.new_major_version
            && self.old_minor_version == self.new_minor_version
            && self.added_fields.is_empty()
            && self.removed_fields.is_empty()
            && self.changed_fields.is_empty()
            && self.added_methods.is_empty()
            && self.removed_methods.is_empty()
            && self.changed_methods.is_empty()
    }
}

#[derive(Debug)]
pub struct JarDiffResult {
    pub old_source: String,
    pub new_source: String,
    pub added_classes: Vec<String>,
    pub removed_classes: Vec<String>,
    pub modified_classes: Vec<ClassDiff>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JarDiffFormat {
    Text,
    Json,
}

pub fn load_jar_classes(reader: impl Read + Seek) -> io::Result<HashMap<String, ClassFile>> {
    let mut zip = zip::ZipArchive::new(reader)?;
    let mut classes = HashMap::new();

    for i in 0..zip.len() {
        let mut file = zip.by_index(i)?;
        if file.name().ends_with(".class") {
            let class = read_class(&mut file)?;
            let name = class.class_internal_name()?;
            classes.insert(name, class);
        }
    }

    Ok(classes)
}

pub fn diff_jars(
    old_reader: impl Read + Seek,
    new_reader: impl Read + Seek,
    old_source: &str,
    new_source: &str,
) -> io::Result<JarDiffResult> {
    let old_classes = load_jar_classes(old_reader)?;
    let new_classes = load_jar_classes(new_reader)?;
    Ok(diff_class_maps(&old_classes, &new_classes, old_source, new_source))
}

fn diff_class_maps(
    old_classes: &HashMap<String, ClassFile>,
    new_classes: &HashMap<String, ClassFile>,
    old_source: &str,
    new_source: &str,
) -> JarDiffResult {
    let old_names: HashSet<&String> = old_classes.keys().collect();
    let new_names: HashSet<&String> = new_classes.keys().collect();

    let mut added_classes: Vec<String> = new_names
        .difference(&old_names)
        .map(|s| (*s).clone())
        .collect();
    added_classes.sort();

    let mut removed_classes: Vec<String> = old_names
        .difference(&new_names)
        .map(|s| (*s).clone())
        .collect();
    removed_classes.sort();

    let mut modified_classes = Vec::new();
    for class_name in old_names.intersection(&new_names) {
        let old_class = &old_classes[*class_name];
        let new_class = &new_classes[*class_name];
        let diff = diff_class(class_name, old_class, new_class);
        if !diff.is_empty() {
            modified_classes.push(diff);
        }
    }
    modified_classes.sort_by(|a, b| a.class_name.cmp(&b.class_name));

    JarDiffResult {
        old_source: old_source.to_owned(),
        new_source: new_source.to_owned(),
        added_classes,
        removed_classes,
        modified_classes,
    }
}

fn diff_class(class_name: &str, old_class: &ClassFile, new_class: &ClassFile) -> ClassDiff {
    let mut diff = ClassDiff {
        class_name: class_name.to_owned(),
        old_access_flags: Some(old_class.access_flags),
        new_access_flags: Some(new_class.access_flags),
        old_major_version: Some(old_class.major_version),
        new_major_version: Some(new_class.major_version),
        old_minor_version: Some(old_class.minor_version),
        new_minor_version: Some(new_class.minor_version),
        added_fields: Vec::new(),
        removed_fields: Vec::new(),
        changed_fields: Vec::new(),
        added_methods: Vec::new(),
        removed_methods: Vec::new(),
        changed_methods: Vec::new(),
    };

    let old_fields = index_fields(old_class);
    let new_fields = index_fields(new_class);
    diff_field_changes(&mut diff, &old_fields, &new_fields);

    let old_methods = index_methods(old_class);
    let new_methods = index_methods(new_class);
    diff_method_changes(&mut diff, &old_methods, &new_methods, old_class, new_class);

    diff
}

fn index_fields(class: &ClassFile) -> HashMap<FieldKey, &FieldInfo> {
    let mut map = HashMap::new();
    for field in &class.field_info {
        if let Ok(key) = field_key(class, field) {
            map.insert(key, field);
        }
    }
    map
}

fn index_methods(class: &ClassFile) -> HashMap<MethodKey, &MethodInfo> {
    let mut map = HashMap::new();
    for method in &class.method_info {
        if let Ok(key) = class.method_key(method) {
            map.insert(key, method);
        }
    }
    map
}

fn diff_field_changes(
    diff: &mut ClassDiff,
    old_fields: &HashMap<FieldKey, &FieldInfo>,
    new_fields: &HashMap<FieldKey, &FieldInfo>,
) {
    let old_keys: HashSet<&FieldKey> = old_fields.keys().collect();
    let new_keys: HashSet<&FieldKey> = new_fields.keys().collect();

    for key in new_keys.difference(&old_keys) {
        diff.added_fields.push((*key).clone());
    }
    diff.added_fields.sort_by(|a, b| a.name.cmp(&b.name));

    for key in old_keys.difference(&new_keys) {
        diff.removed_fields.push((*key).clone());
    }
    diff.removed_fields.sort_by(|a, b| a.name.cmp(&b.name));

    for key in old_keys.intersection(&new_keys) {
        let old_field = old_fields[*key];
        let new_field = new_fields[*key];
        if old_field.access_flags != new_field.access_flags {
            diff.changed_fields.push(FieldChange {
                key: (*key).clone(),
                old_access_flags: old_field.access_flags,
                new_access_flags: new_field.access_flags,
            });
        }
    }
    diff.changed_fields.sort_by(|a, b| a.key.name.cmp(&b.key.name));
}

fn diff_method_changes(
    diff: &mut ClassDiff,
    old_methods: &HashMap<MethodKey, &MethodInfo>,
    new_methods: &HashMap<MethodKey, &MethodInfo>,
    old_class: &ClassFile,
    new_class: &ClassFile,
) {
    let old_keys: HashSet<&MethodKey> = old_methods.keys().collect();
    let new_keys: HashSet<&MethodKey> = new_methods.keys().collect();

    for key in new_keys.difference(&old_keys) {
        diff.added_methods.push((*key).clone());
    }
    diff.added_methods.sort_by(|a, b| a.name.cmp(&b.name));

    for key in old_keys.difference(&new_keys) {
        diff.removed_methods.push((*key).clone());
    }
    diff.removed_methods.sort_by(|a, b| a.name.cmp(&b.name));

    for key in old_keys.intersection(&new_keys) {
        let old_method = old_methods[*key];
        let new_method = new_methods[*key];
        let access_changed = old_method.access_flags != new_method.access_flags;
        let bytecode_changed = method_body_fingerprint(old_class, old_method)
            != method_body_fingerprint(new_class, new_method);
        if access_changed || bytecode_changed {
            diff.changed_methods.push(MethodChange {
                key: (*key).clone(),
                old_access_flags: old_method.access_flags,
                new_access_flags: new_method.access_flags,
                bytecode_changed,
            });
        }
    }
    diff.changed_methods.sort_by(|a, b| a.key.name.cmp(&b.key.name));
}

fn field_key(class: &ClassFile, field: &FieldInfo) -> io::Result<FieldKey> {
    Ok(FieldKey {
        class_name: class.class_internal_name()?,
        name: class.get_constant_utf8(field.name_index)?.to_owned(),
        descriptor: class.get_constant_utf8(field.descriptor_index)?.to_owned(),
    })
}

pub fn write_jar_diff_report(
    result: &JarDiffResult,
    path: Option<&Path>,
    format: JarDiffFormat,
) -> io::Result<()> {
    match path {
        Some(path) => {
            let mut file = File::create(path)?;
            write_report(result, format, &mut file)
        }
        None => {
            let stdout = io::stdout();
            let mut handle = stdout.lock();
            write_report(result, format, &mut handle)
        }
    }
}

fn write_report(result: &JarDiffResult, format: JarDiffFormat, out: &mut impl Write) -> io::Result<()> {
    match format {
        JarDiffFormat::Text => write_text_report(result, out),
        JarDiffFormat::Json => write_json_report(result, out),
    }
}

fn write_text_report(result: &JarDiffResult, out: &mut impl Write) -> io::Result<()> {
    writeln!(out, "JAR Diff")?;
    writeln!(out, "  Old: {}", result.old_source)?;
    writeln!(out, "  New: {}", result.new_source)?;
    writeln!(out)?;

    writeln!(out, "Added classes ({}):", result.added_classes.len())?;
    for class_name in &result.added_classes {
        writeln!(out, "  {class_name}")?;
    }
    writeln!(out)?;

    writeln!(out, "Removed classes ({}):", result.removed_classes.len())?;
    for class_name in &result.removed_classes {
        writeln!(out, "  {class_name}")?;
    }
    writeln!(out)?;

    writeln!(out, "Modified classes ({}):", result.modified_classes.len())?;
    for class_diff in &result.modified_classes {
        writeln!(out)?;
        writeln!(out, "  {}", class_diff.class_name)?;

        if class_diff.old_access_flags != class_diff.new_access_flags {
            writeln!(
                out,
                "    Class access: {} -> {}",
                format_access_flags(class_diff.old_access_flags.unwrap_or(0), false),
                format_access_flags(class_diff.new_access_flags.unwrap_or(0), false)
            )?;
        }
        if class_diff.old_major_version != class_diff.new_major_version
            || class_diff.old_minor_version != class_diff.new_minor_version
        {
            writeln!(
                out,
                "    JVM version: {}.{} -> {}.{}",
                class_diff.old_major_version.unwrap_or(0),
                class_diff.old_minor_version.unwrap_or(0),
                class_diff.new_major_version.unwrap_or(0),
                class_diff.new_minor_version.unwrap_or(0)
            )?;
        }

        writeln!(out, "    Added fields ({}):", class_diff.added_fields.len())?;
        for field in &class_diff.added_fields {
            writeln!(out, "      {}", field.name)?;
        }

        writeln!(out, "    Removed fields ({}):", class_diff.removed_fields.len())?;
        for field in &class_diff.removed_fields {
            writeln!(out, "      {}", field.display_signature())?;
        }

        writeln!(out, "    Changed fields ({}):", class_diff.changed_fields.len())?;
        for change in &class_diff.changed_fields {
            writeln!(out, "      {}", change.key.display_signature())?;
            writeln!(
                out,
                "        access: {} -> {}",
                format_access_flags(change.old_access_flags, true),
                format_access_flags(change.new_access_flags, true)
            )?;
        }

        writeln!(out, "    Added methods ({}):", class_diff.added_methods.len())?;
        for method in &class_diff.added_methods {
            writeln!(out, "      {}", method.display_signature())?;
        }

        writeln!(out, "    Removed methods ({}):", class_diff.removed_methods.len())?;
        for method in &class_diff.removed_methods {
            writeln!(out, "      {}", method.display_signature())?;
        }

        writeln!(out, "    Changed methods ({}):", class_diff.changed_methods.len())?;
        for change in &class_diff.changed_methods {
            writeln!(out, "      {}", change.key.display_signature())?;
            if change.old_access_flags != change.new_access_flags {
                writeln!(
                    out,
                    "        access: {} -> {}",
                    format_access_flags(change.old_access_flags, false),
                    format_access_flags(change.new_access_flags, false)
                )?;
            }
            if change.bytecode_changed {
                writeln!(out, "        bytecode: changed")?;
            }
        }
    }

    Ok(())
}

impl FieldKey {
    pub fn display_signature(&self) -> String {
        format!("{}.{}:{}", self.class_name, self.name, self.descriptor)
    }
}

fn write_json_report(result: &JarDiffResult, out: &mut impl Write) -> io::Result<()> {
    writeln!(out, "{{")?;
    writeln!(out, "  \"old_source\": {:?},", result.old_source)?;
    writeln!(out, "  \"new_source\": {:?},", result.new_source)?;
    writeln!(out, "  \"added_classes\": {:?},", result.added_classes)?;
    writeln!(out, "  \"removed_classes\": {:?},", result.removed_classes)?;
    writeln!(out, "  \"modified_classes\": [")?;
    for (i, class_diff) in result.modified_classes.iter().enumerate() {
        let comma = if i + 1 == result.modified_classes.len() {
            ""
        } else {
            ","
        };
        writeln!(out, "    {{")?;
        writeln!(out, "      \"class_name\": {:?},", class_diff.class_name)?;
        writeln!(
            out,
            "      \"added_fields\": {:?},",
            class_diff
                .added_fields
                .iter()
                .map(|f| f.name.clone())
                .collect::<Vec<_>>()
        )?;
        writeln!(
            out,
            "      \"removed_fields\": {:?},",
            class_diff
                .removed_fields
                .iter()
                .map(|f| f.display_signature())
                .collect::<Vec<_>>()
        )?;
        writeln!(out, "      \"changed_fields\": [")?;
        for (j, change) in class_diff.changed_fields.iter().enumerate() {
            let field_comma = if j + 1 == class_diff.changed_fields.len() {
                ""
            } else {
                ","
            };
            writeln!(out, "        {{")?;
            writeln!(out, "          \"field\": {:?},", change.key.display_signature())?;
            writeln!(
                out,
                "          \"old_access\": {:?},",
                format_access_flags(change.old_access_flags, true)
            )?;
            writeln!(
                out,
                "          \"new_access\": {:?}",
                format_access_flags(change.new_access_flags, true)
            )?;
            writeln!(out, "        }}{field_comma}")?;
        }
        writeln!(out, "      ],")?;
        writeln!(
            out,
            "      \"added_methods\": {:?},",
            class_diff
                .added_methods
                .iter()
                .map(|m| m.display_signature())
                .collect::<Vec<_>>()
        )?;
        writeln!(
            out,
            "      \"removed_methods\": {:?},",
            class_diff
                .removed_methods
                .iter()
                .map(|m| m.display_signature())
                .collect::<Vec<_>>()
        )?;
        writeln!(out, "      \"changed_methods\": [")?;
        for (j, change) in class_diff.changed_methods.iter().enumerate() {
            let method_comma = if j + 1 == class_diff.changed_methods.len() {
                ""
            } else {
                ","
            };
            writeln!(out, "        {{")?;
            writeln!(out, "          \"method\": {:?},", change.key.display_signature())?;
            writeln!(
                out,
                "          \"old_access\": {:?},",
                format_access_flags(change.old_access_flags, false)
            )?;
            writeln!(
                out,
                "          \"new_access\": {:?},",
                format_access_flags(change.new_access_flags, false)
            )?;
            writeln!(
                out,
                "          \"bytecode_changed\": {}",
                change.bytecode_changed
            )?;
            writeln!(out, "        }}{method_comma}")?;
        }
        writeln!(out, "      ]")?;
        writeln!(out, "    }}{comma}")?;
    }
    writeln!(out, "  ]")?;
    writeln!(out, "}}")?;
    Ok(())
}

pub(crate) fn format_access_flags(flags: u16, is_field: bool) -> String {
    let mut parts = Vec::new();

    if flags & crate::ACC_PUBLIC != 0 {
        parts.push("public");
    } else if flags & crate::ACC_PRIVATE != 0 {
        parts.push("private");
    } else if flags & crate::ACC_PROTECTED != 0 {
        parts.push("protected");
    }

    if flags & ACC_STATIC != 0 {
        parts.push("static");
    }
    if flags & crate::ACC_FINAL != 0 {
        parts.push("final");
    }
    if is_field {
        if flags & crate::ACC_VOLATILE != 0 {
            parts.push("volatile");
        }
        if flags & crate::ACC_TRANSIENT != 0 {
            parts.push("transient");
        }
    }

    if parts.is_empty() {
        "package-private".to_owned()
    } else {
        parts.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    #[test]
    fn test_format_access_flags() {
        assert_eq!(
            "public static",
            format_access_flags(ACC_STATIC | crate::ACC_PUBLIC, false)
        );
        assert_eq!("private", format_access_flags(crate::ACC_PRIVATE, true));
        assert_eq!("package-private", format_access_flags(0, false));
    }

    #[test]
    fn test_method_body_fingerprint() -> io::Result<()> {
        let f = File::open("testdata/deadcode/deadcode/Helper.class")?;
        let class = read_class(f)?;
        let method = class
            .method_info
            .iter()
            .find(|m| class.get_constant_utf8(m.name_index).unwrap() == "used")
            .unwrap();
        assert!(method_body_fingerprint(&class, method).is_some());
        Ok(())
    }

    #[test]
    fn test_diff_jardiff_fixtures() -> io::Result<()> {
        let old = File::open("testdata/jardiff/jardiff-v1.jar")?;
        let new = File::open("testdata/jardiff/jardiff-v2.jar")?;
        let result = diff_jars(old, new, "jardiff-v1.jar", "jardiff-v2.jar")?;

        assert!(result.added_classes.contains(&"jardiff/NewClass".to_owned()));
        assert!(result.removed_classes.contains(&"jardiff/Removed".to_owned()));

        let helper = result
            .modified_classes
            .iter()
            .find(|d| d.class_name == "jardiff/Helper")
            .expect("Helper should be modified");

        assert!(helper.added_fields.iter().any(|f| f.name == "version"));
        assert!(helper.removed_methods.iter().any(|m| m.name == "dead"));
        assert!(helper.added_methods.iter().any(|m| m.name == "newMethod"));

        let used_change = helper
            .changed_methods
            .iter()
            .find(|m| m.key.name == "used")
            .expect("used should be changed");
        assert_ne!(used_change.old_access_flags, used_change.new_access_flags);
        assert!(used_change.bytecode_changed);

        Ok(())
    }
}
