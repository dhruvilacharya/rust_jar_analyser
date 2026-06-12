use classy::{
    analyze_class_file, analyze_jar, audit_server::run_audit_server, decompile_class_with_dead_code,
    decompile_jar, decompile_jar_with_dead_code, diff_jars, analyze_input_dependencies,
    read_class, write_dead_code_report, write_jar_diff_report, ACC_STATIC, DeadCodeResult,
    EntryPointConfig, JarDiffFormat, ReportFormat,
};
use glob::glob;
use regex::Regex;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::exit;
use structopt::StructOpt;

#[derive(Debug, StructOpt)]
#[structopt(name = "classy", about = "Java class file utilities")]
enum Opt {
    DecompileJar {
        #[structopt(short, long)]
        verbose: bool,

        #[structopt(parse(from_os_str))]
        input: PathBuf,

        #[structopt(parse(from_os_str))]
        output: PathBuf,
    },
    SearchJars {
        #[structopt(parse(from_os_str))]
        input: PathBuf,

        #[structopt(short, long)]
        pattern: String,
    },
    DiffJar {
        #[structopt(short, long)]
        verbose: bool,

        #[structopt(parse(from_os_str))]
        old: PathBuf,

        #[structopt(parse(from_os_str))]
        new: PathBuf,

        #[structopt(short, long)]
        output: Option<PathBuf>,

        #[structopt(long, default_value = "text")]
        format: String,
    },
    DetectDeadCode {
        #[structopt(short, long)]
        verbose: bool,

        #[structopt(parse(from_os_str))]
        input: PathBuf,

        #[structopt(parse(from_os_str))]
        output: PathBuf,

        /// Entry point modes: main, clinit, public
        #[structopt(long = "entry", default_value = "main")]
        entries: Vec<String>,

        /// Regex matched against class name, method name, or full signature
        #[structopt(long = "entry-pattern")]
        entry_patterns: Vec<String>,

        /// Regex matched against class name only
        #[structopt(long = "entry-class-pattern")]
        entry_class_patterns: Vec<String>,

        #[structopt(parse(from_os_str))]
        report: Option<PathBuf>,

        #[structopt(long, default_value = "text")]
        report_format: String,
    },
    AuditDeps {
        #[structopt(parse(from_os_str))]
        input: PathBuf,

        #[structopt(long, default_value = "8765")]
        port: u16,

        #[structopt(long)]
        no_open: bool,
    },
}

fn main() -> io::Result<()> {
    match Opt::from_args() {
        Opt::DecompileJar {
            verbose,
            input,
            output,
        } => {
            let f = File::open(input)?;
            match decompile_jar(f, &output, verbose) {
                Ok(_) => {}
                Err(e) => {
                    println!("{}", e);
                    exit(-1);
                }
            }
        }
        Opt::SearchJars { input, pattern } => {
            let re = Regex::new(&pattern).unwrap();
            let glob_pattern = format!("{}/*.jar", input.display());
            for entry in glob(&glob_pattern).expect("Failed to read glob pattern") {
                match entry {
                    Ok(path) => {
                        let mut found = false;
                        let name = format!("{:?}", path.display());
                        let f = File::open(path)?;
                        let mut zip = zip::ZipArchive::new(f)?;
                        for i in 0..zip.len() {
                            let mut file = zip.by_index(i)?;
                            if file.name().ends_with(".class") {
                                if re.is_match(file.name()) {
                                    if !found {
                                        println!("Found matches in {name}:");
                                        found = true;
                                    }
                                    println!("MATCH: CLASS: {}", file.name());
                                }

                                let class = read_class(&mut file)?;
                                for method in &class.method_info {
                                    let method_name = class.get_constant_utf8(method.name_index)?;
                                    if re.is_match(method_name) {
                                        if !found {
                                            println!("Found matches in {name}:");
                                            found = true;
                                        }
                                        println!(
                                            "MATCH: CLASS: {} METHOD: {} STATIC: {}",
                                            file.name(),
                                            method_name,
                                            method.access_flags & ACC_STATIC > 0
                                        );
                                    }
                                }

                                for field in &class.field_info {
                                    let field_name = class.get_constant_utf8(field.name_index)?;
                                    if re.is_match(field_name) {
                                        if !found {
                                            println!("Found matches in {name}:");
                                            found = true;
                                        }
                                        println!(
                                            "MATCH: CLASS: {} FIELD: {} STATIC: {}",
                                            file.name(),
                                            field_name,
                                            field.access_flags & ACC_STATIC > 0
                                        );
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => println!("{:?}", e),
                }
            }
        }
        Opt::DiffJar {
            verbose,
            old,
            new,
            output,
            format,
        } => {
            let format = parse_jar_diff_format(&format)?;
            let old_source = old.display().to_string();
            let new_source = new.display().to_string();
            let old_file = File::open(&old)?;
            let new_file = File::open(&new)?;
            let result = diff_jars(old_file, new_file, &old_source, &new_source)?;

            if let Some(ref path) = output {
                write_jar_diff_report(&result, Some(path), format)?;
            } else {
                write_jar_diff_report(&result, None, format)?;
            }

            if verbose {
                println!(
                    "JAR diff complete: {} added, {} removed, {} modified classes",
                    result.added_classes.len(),
                    result.removed_classes.len(),
                    result.modified_classes.len()
                );
            }
        }
        Opt::DetectDeadCode {
            verbose,
            input,
            output,
            entries,
            entry_patterns,
            entry_class_patterns,
            report,
            report_format,
        } => {
            let config = build_entry_config(&entries, &entry_patterns, &entry_class_patterns)?;
            let report_format = parse_report_format(&report_format)?;
            let source = input.display().to_string();
            let result = analyze_input(&input, &config, &source)?;

            fs::create_dir_all(&output)?;
            let report_path = report.unwrap_or_else(|| output.join("dead-code-report.txt"));
            write_dead_code_report(&result, &report_path, report_format)?;

            if input.extension().and_then(|s| s.to_str()) == Some("jar") {
                let jar = File::open(&input)?;
                decompile_jar_with_dead_code(jar, &output, &result, verbose)?;
            } else {
                let class_file = File::open(&input)?;
                let class = read_class(class_file)?;
                let output_path = output.join(input.file_name().unwrap_or_default());
                decompile_class_with_dead_code(&class, &output_path, &result)?;
            }

            println!(
                "Dead code analysis complete: {} reachable, {} dead",
                result.reachable.len(),
                result.dead.len()
            );
            println!("Report written to {}", report_path.display());
        }
        Opt::AuditDeps {
            input,
            port,
            no_open,
        } => {
            let result = analyze_input_dependencies(&input)?;
            println!(
                "Dependency analysis complete: {} classes, {} edges, {} cycles",
                result.classes.len(),
                result.edges.len(),
                result.cycles.len()
            );
            run_audit_server(result, port, !no_open)?;
        }
    }
    Ok(())
}

fn build_entry_config(
    entries: &[String],
    entry_patterns: &[String],
    entry_class_patterns: &[String],
) -> io::Result<EntryPointConfig> {
    let mut config = EntryPointConfig {
        include_main: false,
        include_clinit: false,
        include_public: false,
        method_patterns: Vec::new(),
        class_patterns: Vec::new(),
    };

    for entry in entries {
        match entry.as_str() {
            "main" => config.include_main = true,
            "clinit" => config.include_clinit = true,
            "public" => config.include_public = true,
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unsupported --entry value: {other}"),
                ));
            }
        }
    }

    for pattern in entry_patterns {
        config
            .method_patterns
            .push(Regex::new(pattern).map_err(|e| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("invalid --entry-pattern: {e}"),
                )
            })?);
    }

    for pattern in entry_class_patterns {
        config
            .class_patterns
            .push(Regex::new(pattern).map_err(|e| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("invalid --entry-class-pattern: {e}"),
                )
            })?);
    }

    Ok(config)
}

fn parse_jar_diff_format(value: &str) -> io::Result<JarDiffFormat> {
    match value {
        "text" => Ok(JarDiffFormat::Text),
        "json" => Ok(JarDiffFormat::Json),
        other => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("unsupported --format value: {other}"),
        )),
    }
}

fn parse_report_format(value: &str) -> io::Result<ReportFormat> {
    match value {
        "text" => Ok(ReportFormat::Text),
        "json" => Ok(ReportFormat::Json),
        other => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("unsupported --report-format value: {other}"),
        )),
    }
}

fn analyze_input(
    input: &Path,
    config: &EntryPointConfig,
    source: &str,
) -> io::Result<DeadCodeResult> {
    if input.extension().and_then(|s| s.to_str()) == Some("jar") {
        let f = File::open(input)?;
        analyze_jar(f, config, source)
    } else {
        let f = File::open(input)?;
        let class = read_class(f)?;
        analyze_class_file(class, source, config)
    }
}
