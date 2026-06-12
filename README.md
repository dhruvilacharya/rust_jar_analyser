# Classy: A Rust Library for Parsing Java Class Files

## Library

Classy is a Rust library for reading Java class files, based on The Java Virtual Machine Specification, Java SE 17 Edition.

https://docs.oracle.com/javase/specs/jvms/se17/html/jvms-4.html

**Note:** Classy parses compiled `.class` bytecode and JAR archives. It does not parse `.java` source files.

### Example Usage:

```rust
let f = File::open("MyClass.class")?;
let class: ClassFile = read_class(f)?;
println!("Class JVM version: {}.{}", class.major_version, class.minor_version);
println!("Class has {} fields and {} methods", class.field_info.len(), class.method_info.len());
```

The `ClassFile` struct contains complete information about a class file:

```rust
pub struct ClassFile {
    minor_version: u16,
    major_version: u16,
    constant_pool: Vec<Constant>,
    access_flags: u16,
    this_class: u16,
    super_class: u16,
    interfaces: Vec<u16>,
    field_info: Vec<FieldInfo>,
    method_info: Vec<MethodInfo>,
    attributes: Vec<Attribute>,
}
```

### Dead Code Detection (Library)

```rust
use classy::{analyze_jar, EntryPointConfig, ReportFormat, write_dead_code_report};
use std::fs::File;

let config = EntryPointConfig::default();
let result = analyze_jar(File::open("myapp.jar")?, &config, "myapp.jar")?;
write_dead_code_report(&result, Path::new("dead-code-report.txt"), ReportFormat::Text)?;
```

### JAR Diff (Library)

Compare two JAR archives and report added, removed, and changed classes, fields, and methods:

```rust
use classy::{diff_jars, write_jar_diff_report, JarDiffFormat};
use std::fs::File;

let result = diff_jars(
    File::open("app-v1.jar")?,
    File::open("app-v2.jar")?,
    "app-v1.jar",
    "app-v2.jar",
)?;
write_jar_diff_report(&result, Some(Path::new("jar-diff-report.txt")), JarDiffFormat::Text)?;
```

Method changes are detected when access modifiers or bytecode bodies differ. Field type changes appear as a remove plus add (different JVM descriptor).

## Command-Line

A command-line tool is included, which provides examples of using the library.

Features:

- Search for a class in a directory full of Jar files using a regular expression.
- Partially decompile all classes in a Jar file (similar to `javap` functionality). Note that this is not a
  full decompiler. It only shows field and method signatures, not implementation code.
- Detect dead code in a JAR or single `.class` file by building a call graph from bytecode and computing reachability from configurable entry points.
- Compare two JAR versions and report added, removed, and changed classes, fields, and methods.

### JAR Diff

Compare two JAR files and print a diff report:

```bash
classy diff-jar app-v1.jar app-v2.jar -v
classy diff-jar app-v1.jar app-v2.jar --output diff-report.txt --format json
```

| Flag | Description |
|------|-------------|
| `--output <path>` | Write report to file (default: stdout) |
| `--format text\|json` | Report format (default: text) |
| `-v` | Print summary counts |

### Dead Code Detection

Analyze a JAR and write an annotated pseudo-Java decompile plus a report:

```bash
classy detect-dead-code myapp.jar output/ \
  --entry main \
  --entry-pattern '@Test' \
  -v
```

Entry point flags (combinable):

| Flag | Description |
|------|-------------|
| `--entry main` | `public static void main(String[])` (default) |
| `--entry clinit` | Static initializers (`<clinit>()V`) |
| `--entry public` | All public methods |
| `--entry-pattern <regex>` | Match class name, method name, or full signature |
| `--entry-class-pattern <regex>` | Match class name only |

Report options:

| Flag | Description |
|------|-------------|
| `--report <path>` | Report output path (default: `<output>/dead-code-report.txt`) |
| `--report-format text\|json` | Report format |

Annotated decompiled output marks unreachable methods:

```java
  // DEAD: not reachable from entry points
  void unusedHelper(int x);
```

Single `.class` files are also supported:

```bash
classy detect-dead-code MyClass.class output/
```

### Analysis Limitations

- Reflection, JNI, serialization, and framework callbacks (Spring, JUnit, servlets) are not detected automatically. Use `--entry-pattern` for those entry points.
- `invokevirtual` resolves the declared receiver type in the constant pool, not all possible overrides in subclasses. Some override methods may be reported as dead incorrectly.
- `invokedynamic` edges are conservative and may hide some dead methods.

## Roadmap

I built this for personal use to help me with a specific task. I am not sure if I will develop it further.
