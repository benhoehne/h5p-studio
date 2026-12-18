use h5p_core::{CoreAssetManifest, H5pAssetPaths, LibrarySet, WorkspaceManager};
use h5p_export::{
    export_session_html, export_session_html_zip, export_session_scorm12, ExportOptions,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CliFormat {
    Scorm,
    Html,
    HtmlZip,
    Both,
}

struct CliArgs {
    input: PathBuf,
    output: PathBuf,
    format: CliFormat,
    options: ExportOptions,
}

fn print_help() {
    println!(
        "h5p-export — Native Rust Core 1.28 SCORM 1.2 & Standalone HTML batch exporter\n\n\
         USAGE:\n  \
           h5p-export --input <file-or-dir> --output <dir> [OPTIONS]\n\n\
         OPTIONS:\n  \
           -i, --input <path>         Input .h5p file or directory of .h5p files (required)\n  \
           -o, --output <path>        Output directory (required)\n  \
           -f, --format <type>        scorm | external | html | htmlzip | both (default: both = html + scorm)\n  \
           -m, --masteryScore <0-100> SCORM mastery score (default: 75)\n  \
           -l, --language <code>      Player language (default: en)\n  \
           -c, --css <path>           Extra CSS file appended to exports\n  \
           --maxWidth <px>            Max content width in px (default: 1200)\n  \
           --marginX <px>             Horizontal margin in px (default: 0)\n  \
           --marginY <px>             Vertical margin in px (default: 20)\n  \
           --brandColor <#rrggbb>     Core 1.28 brand color\n  \
           --brandFont <family>       Core 1.28 brand font (or inherit)\n  \
           --showRights               Show Rights of Use button\n  \
           --showEmbed                Show Embed button in HTML export\n  \
           -h, --help                 Show this help"
    );
}

fn parse_format(v: &str) -> Result<CliFormat, String> {
    match v.to_ascii_lowercase().as_str() {
        "scorm" => Ok(CliFormat::Scorm),
        "external" | "html" => Ok(CliFormat::Html),
        "htmlzip" | "html-zip" => Ok(CliFormat::HtmlZip),
        "both" => Ok(CliFormat::Both),
        _ => Err(format!("Invalid --format value: {v}")),
    }
}

fn parse_args() -> Result<Option<CliArgs>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        print_help();
        return Ok(None);
    }

    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut format = CliFormat::Both;
    let mut options = ExportOptions::default();

    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let next_val = |idx: &mut usize, name: &str| -> Result<String, String> {
            *idx += 1;
            args.get(*idx)
                .cloned()
                .ok_or_else(|| format!("Missing value for {name}"))
        };
        match flag {
            "-i" | "--input" => input = Some(PathBuf::from(next_val(&mut i, flag)?)),
            "-o" | "--output" => output = Some(PathBuf::from(next_val(&mut i, flag)?)),
            "-f" | "--format" => {
                let v = next_val(&mut i, flag)?;
                format = parse_format(&v)?;
            }
            "-m" | "--masteryScore" => {
                let v = next_val(&mut i, flag)?;
                let n: u8 = v
                    .parse()
                    .map_err(|_| format!("Invalid --masteryScore: {v}"))?;
                if n > 100 {
                    return Err("--masteryScore must be between 0 and 100".into());
                }
                options.mastery_score = n;
            }
            "-l" | "--language" => options.language = next_val(&mut i, flag)?,
            "-c" | "--css" => {
                let p = PathBuf::from(next_val(&mut i, flag)?);
                let css = fs::read_to_string(&p)
                    .map_err(|e| format!("Failed reading CSS file {}: {e}", p.display()))?;
                options.extra_css = Some(css);
            }
            "--maxWidth" => {
                let v = next_val(&mut i, flag)?;
                options.max_width =
                    Some(v.parse().map_err(|_| format!("Invalid --maxWidth: {v}"))?);
            }
            "--marginX" => {
                let v = next_val(&mut i, flag)?;
                options.margin_x = v.parse().map_err(|_| format!("Invalid --marginX: {v}"))?;
            }
            "--marginY" => {
                let v = next_val(&mut i, flag)?;
                options.margin_y = v.parse().map_err(|_| format!("Invalid --marginY: {v}"))?;
            }
            "--brandColor" => options.brand_color = Some(next_val(&mut i, flag)?),
            "--brandFont" => options.brand_font = Some(next_val(&mut i, flag)?),
            "--showRights" => options.show_rights = true,
            "--showEmbed" => options.show_embed = true,
            other => return Err(format!("Unknown argument: {other}")),
        }
        i += 1;
    }

    let input = input.ok_or_else(|| "Missing required --input <path>".to_string())?;
    let output = output.ok_or_else(|| "Missing required --output <path>".to_string())?;
    Ok(Some(CliArgs {
        input,
        output,
        format,
        options,
    }))
}

fn collect_h5p_files(input: &Path) -> Result<Vec<PathBuf>, String> {
    if input.is_file() {
        return Ok(vec![input.to_path_buf()]);
    }
    if !input.is_dir() {
        return Err(format!("Input path does not exist: {}", input.display()));
    }
    let mut files: Vec<PathBuf> = fs::read_dir(input)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("h5p"))
        })
        .collect();
    files.sort();
    Ok(files)
}

fn main() -> ExitCode {
    let parsed = match parse_args() {
        Ok(Some(a)) => a,
        Ok(None) => return ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("Usage error: {msg}");
            return ExitCode::from(2);
        }
    };

    let files = match collect_h5p_files(&parsed.input) {
        Ok(f) => f,
        Err(msg) => {
            eprintln!("Error: {msg}");
            return ExitCode::from(1);
        }
    };
    if files.is_empty() {
        println!("No .h5p files found in {}", parsed.input.display());
        return ExitCode::SUCCESS;
    }

    let assets = match H5pAssetPaths::discover(&[], None) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Error discovering H5P assets: {e}");
            return ExitCode::from(1);
        }
    };
    let manifest = match CoreAssetManifest::embedded_v128() {
        Ok(m) => m,
        Err(e) => {
            eprintln!("Error loading Core 1.28 manifest: {e}");
            return ExitCode::from(1);
        }
    };
    let ws = match WorkspaceManager::new(assets, manifest) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("Error initializing workspace: {e}");
            return ExitCode::from(1);
        }
    };

    let mut failed = 0usize;
    for (idx, path) in files.iter().enumerate() {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("package");
        println!("[{}/{}] Exporting {stem}…", idx + 1, files.len());

        let pkg_out = parsed.output.join(stem);
        let res: Result<(), String> = (|| {
            let doc = ws
                .open_h5p(path, LibrarySet::V128)
                .map_err(|e| e.to_string())?;
            if matches!(parsed.format, CliFormat::Html | CliFormat::Both) {
                let html_dir = pkg_out.join("HTML");
                export_session_html(&ws, &doc.session_id, &html_dir, &parsed.options)
                    .map_err(|e| e.to_string())?;
            }
            if parsed.format == CliFormat::HtmlZip {
                let html_zip = pkg_out.join("HTML-ZIP").join(format!("{stem}.zip"));
                export_session_html_zip(&ws, &doc.session_id, &html_zip, &parsed.options)
                    .map_err(|e| e.to_string())?;
            }
            if matches!(parsed.format, CliFormat::Scorm | CliFormat::Both) {
                let scorm_zip = pkg_out.join("SCORM").join(format!("{stem}.zip"));
                export_session_scorm12(&ws, &doc.session_id, &scorm_zip, &parsed.options)
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        })();

        if let Err(err) = res {
            eprintln!("  FAILED {stem}: {err}");
            let _ = fs::remove_dir_all(&pkg_out);
            failed += 1;
        } else {
            println!("  OK -> {}", pkg_out.display());
        }
    }

    if failed > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_values_parse() {
        assert_eq!(parse_format("htmlzip"), Ok(CliFormat::HtmlZip));
        assert_eq!(parse_format("HTML-ZIP"), Ok(CliFormat::HtmlZip));
        assert_eq!(parse_format("html"), Ok(CliFormat::Html));
        assert_eq!(parse_format("external"), Ok(CliFormat::Html));
        assert_eq!(parse_format("scorm"), Ok(CliFormat::Scorm));
        assert_eq!(parse_format("both"), Ok(CliFormat::Both));
        assert!(parse_format("zip").is_err());
    }
}
