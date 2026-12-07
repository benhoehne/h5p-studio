use crate::bundle::{build_export_bundle, TemplateKind};
use crate::{ExportError, ExportOptions, ExportSummary, Result};
use h5p_core::libraries::InstalledLibrary;
use h5p_core::manifest::{CoreAssetManifest, H5pAssetPaths};
use h5p_core::types::{H5pJson, LibraryId};
use h5p_core::WorkspaceManager;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const SCORM_API_WRAPPER_JS: &[u8] = include_bytes!("../assets/scorm12/SCORM_API_wrapper.js");
const H5P_ADAPTOR_JS: &[u8] = include_bytes!("../assets/scorm12/h5p-adaptor.js");
const XSD_ADLCP: &[u8] = include_bytes!("../assets/scorm12/adlcp_rootv1p2.xsd");
const XSD_IMS_XML: &[u8] = include_bytes!("../assets/scorm12/ims_xml.xsd");
const XSD_IMSCP: &[u8] = include_bytes!("../assets/scorm12/imscp_rootv1p1p2.xsd");
const XSD_IMSMD: &[u8] = include_bytes!("../assets/scorm12/imsmd_rootv1p2p1.xsd");

/// Converts an arbitrary string into a valid XML Schema `xs:ID` (letters, digits, `_`, `.`, `-`,
/// never starting with a digit or punctuation).
pub fn to_xml_id(raw: &str) -> String {
    let mut id: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if id.is_empty()
        || !id
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
    {
        id.insert(0, '_');
    }
    id
}

pub fn escape_xml(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Builds a schema-valid SCORM 1.2 `imsmanifest.xml` (no post-processing needed).
pub fn build_imsmanifest_xml(
    identifier: &str,
    organization: &str,
    title: &str,
    mastery_score: u8,
    resource_files: &[String],
) -> String {
    let manifest_id = to_xml_id(identifier);
    let org_id = to_xml_id(organization);
    let item_id = to_xml_id(&format!("item_{manifest_id}"));
    let res_id = to_xml_id(&format!("resource_{manifest_id}"));
    let title_xml = escape_xml(title);
    let mastery = mastery_score.min(100);

    let mut files_xml = String::new();
    for f in resource_files {
        files_xml.push_str(&format!("      <file href=\"{}\"/>\n", escape_xml(f)));
    }

    format!(
        r#"<?xml version="1.0" encoding="utf-8" standalone="no"?>
<manifest identifier="{manifest_id}" version="1" xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_rootv1p2" xmlns="http://www.imsproject.org/xsd/imscp_rootv1p1p2" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="http://www.imsproject.org/xsd/imscp_rootv1p1p2 imscp_rootv1p1p2.xsd http://www.imsglobal.org/xsd/imsmd_rootv1p2p1 imsmd_rootv1p2p1.xsd http://www.adlnet.org/xsd/adlcp_rootv1p2 adlcp_rootv1p2.xsd">
  <metadata>
    <schema>ADL SCORM</schema>
    <schemaversion>1.2</schemaversion>
    <adlcp:location>metadata.xml</adlcp:location>
  </metadata>
  <organizations default="{org_id}">
    <organization identifier="{org_id}">
      <title>{title_xml}</title>
      <item identifier="{item_id}" identifierref="{res_id}">
        <title>{title_xml}</title>
        <metadata>
          <schema>ADL SCORM</schema>
          <schemaversion>1.2</schemaversion>
          <adlcp:location>metadata.xml</adlcp:location>
        </metadata>
        <adlcp:masteryscore>{mastery}</adlcp:masteryscore>
      </item>
      <metadata>
        <schema>ADL SCORM</schema>
        <schemaversion>1.2</schemaversion>
        <adlcp:location>metadata.xml</adlcp:location>
      </metadata>
    </organization>
  </organizations>
  <resources>
    <resource identifier="{res_id}" type="webcontent" href="index.html" adlcp:scormtype="sco">
      <metadata>
        <schema>ADL SCORM</schema>
        <schemaversion>1.2</schemaversion>
        <adlcp:location>metadata.xml</adlcp:location>
      </metadata>
{files_xml}    </resource>
  </resources>
</manifest>
"#
    )
}

pub fn build_metadata_xml(title: &str, language: &str, author: &str, size_bytes: u64) -> String {
    let title_xml = escape_xml(title);
    let lang_xml = escape_xml(language);
    let author_xml = escape_xml(author);
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<lom xmlns="http://www.imsglobal.org/xsd/imsmd_rootv1p2p1" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="http://www.imsglobal.org/xsd/imsmd_rootv1p2p1 imsmd_rootv1p2p1.xsd">
  <general>
    <title>
      <langstring xml:lang="{lang_xml}">{title_xml}</langstring>
    </title>
    <language>{lang_xml}</language>
  </general>
  <lifecycle>
    <version>
      <langstring xml:lang="{lang_xml}">1.0.0</langstring>
    </version>
    <contribute>
      <centity>
        <vcard>BEGIN:VCARD&#10;FN:{author_xml}&#10;END:VCARD</vcard>
      </centity>
    </contribute>
  </lifecycle>
  <technical>
    <format>text/html</format>
    <size>{size_bytes}</size>
    <location>index.html</location>
  </technical>
  <rights>
    <cost>
      <source>
        <langstring xml:lang="x-none">LOMv1.0</langstring>
      </source>
      <value>
        <langstring xml:lang="x-none">no</langstring>
      </value>
    </cost>
    <copyrightandotherrestrictions>
      <source>
        <langstring xml:lang="x-none">LOMv1.0</langstring>
      </source>
      <value>
        <langstring xml:lang="x-none">no</langstring>
      </value>
    </copyrightandotherrestrictions>
  </rights>
</lom>
"#
    )
}

/// Exports a package to a schema-valid SCORM 1.2 ZIP archive written atomically (`tmp -> verify -> rename`).
#[allow(clippy::too_many_arguments)]
pub fn export_scorm12(
    assets: &H5pAssetPaths,
    manifest: &CoreAssetManifest,
    h5p_json: &H5pJson,
    content_json: &Value,
    content_dir: &Path,
    library_view: &HashMap<LibraryId, InstalledLibrary>,
    zip_path: &Path,
    options: &ExportOptions,
) -> Result<ExportSummary> {
    let bundled = build_export_bundle(
        assets,
        manifest,
        h5p_json,
        content_json,
        content_dir,
        library_view,
        options,
        TemplateKind::Scorm12,
    )?;

    let mut resource_files = vec![
        "SCORM_API_wrapper.js".to_string(),
        "h5p-adaptor.js".to_string(),
        "index.html".to_string(),
    ];
    resource_files.extend(bundled.content_files.iter().cloned());
    resource_files.sort();
    resource_files.dedup();

    let mut total_size =
        (bundled.html.len() + SCORM_API_WRAPPER_JS.len() + H5P_ADAPTOR_JS.len()) as u64;
    for rel in &bundled.content_files {
        if let Ok(meta) = fs::metadata(content_dir.join(rel)) {
            total_size = total_size.saturating_add(meta.len());
        }
    }

    let manifest_xml = build_imsmanifest_xml(
        &format!("h5p_studio_{}", bundled.content_id),
        &bundled.author,
        &bundled.title,
        options.mastery_score,
        &resource_files,
    );
    let metadata_xml = build_metadata_xml(
        &bundled.title,
        &bundled.language,
        &bundled.author,
        total_size,
    );

    if let Some(parent) = zip_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let tmp_name = format!(
        ".{}.{}.tmp",
        zip_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("scorm.zip"),
        uuid::Uuid::new_v4()
    );
    let tmp_path = zip_path.with_file_name(tmp_name);

    let write_res: Result<()> = (|| {
        let file = File::create(&tmp_path)?;
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let static_entries: &[(&str, &[u8])] = &[
            ("SCORM_API_wrapper.js", SCORM_API_WRAPPER_JS),
            ("h5p-adaptor.js", H5P_ADAPTOR_JS),
            ("index.html", bundled.html.as_bytes()),
            ("imsmanifest.xml", manifest_xml.as_bytes()),
            ("metadata.xml", metadata_xml.as_bytes()),
            ("adlcp_rootv1p2.xsd", XSD_ADLCP),
            ("ims_xml.xsd", XSD_IMS_XML),
            ("imscp_rootv1p1p2.xsd", XSD_IMSCP),
            ("imsmd_rootv1p2p1.xsd", XSD_IMSMD),
        ];
        for (name, bytes) in static_entries {
            zip.start_file(*name, opts)?;
            zip.write_all(bytes)?;
        }

        for rel in &bundled.content_files {
            let src = content_dir.join(rel);
            let data = fs::read(&src)?;
            zip.start_file(rel, opts)?;
            zip.write_all(&data)?;
        }

        let finished = zip.finish()?;
        finished.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = File::open(&tmp_path)
        .map_err(ExportError::Io)
        .and_then(|f| {
            let _archive = ZipArchive::new(f)?;
            Ok(())
        })
    {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, zip_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(ExportError::Io(err));
    }

    #[cfg(unix)]
    if let Some(parent) = zip_path.parent() {
        if !parent.as_os_str().is_empty() {
            if let Ok(dir) = File::open(parent) {
                let _ = dir.sync_all();
            }
        }
    }

    Ok(ExportSummary {
        output_path: zip_path.to_string_lossy().to_string(),
        media_files_count: bundled.content_files.len(),
        html_bytes: bundled.html.len(),
    })
}

/// Exports an active `WorkspaceManager` session to a SCORM 1.2 ZIP archive.
pub fn export_session_scorm12(
    workspace: &WorkspaceManager,
    session_id: &str,
    zip_path: &Path,
    options: &ExportOptions,
) -> Result<ExportSummary> {
    let session_arc = workspace.get_session(session_id)?;
    let (h5p_json, content_json, content_dir, library_view) = {
        let s = session_arc.read();
        (
            s.h5p_json.clone(),
            s.content_json.clone(),
            s.content_dir(),
            std::sync::Arc::clone(&s.library_view),
        )
    };
    export_scorm12(
        &workspace.assets,
        &workspace.manifest,
        &h5p_json,
        &content_json,
        &content_dir,
        &library_view,
        zip_path,
        options,
    )
}
