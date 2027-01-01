//! Against the real official hub, so only on request:
//! `H5P_LIVE_HUB=1 cargo test -p h5p-core --test hub_live -- --ignored --nocapture`
use h5p_core::install::InstallOutcome;
use h5p_core::{
    start_server, CoreAssetManifest, H5pAssetPaths, LibrarySet, SavePayload, WorkspaceManager,
    OFFICIAL_HUB_URL,
};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

#[tokio::test]
#[ignore = "needs the network, set H5P_LIVE_HUB=1"]
async fn a_type_from_the_official_hub_is_installed_used_saved_and_opened_again() {
    if std::env::var_os("H5P_LIVE_HUB").is_none() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/h5p");
    let mut paths = H5pAssetPaths::discover(&[assets], Some(tmp.path().join("user"))).unwrap();
    paths.classic_libraries_dir = tmp.path().join("none");
    paths.v128_libraries_dir = None;
    let ws = WorkspaceManager::new(paths, CoreAssetManifest::embedded_v128().unwrap()).unwrap();
    let ws = Arc::new(ws);
    ws.set_install_approver(Arc::new(|request| {
        println!("{}", request.question());
        Box::pin(async { true })
    }));
    ws.set_hub_config(Some(OFFICIAL_HUB_URL), None).unwrap();
    let (_, count) = ws.refresh_hub_registry().await.unwrap();
    println!("\n{count} content types");
    assert!(count > 40);
    println!("{:?}", ws.installability("H5P.Accordion"));

    let outcome = ws
        .install_library_from_hub(None, "H5P.Accordion")
        .await
        .unwrap();
    assert!(matches!(outcome, InstallOutcome::Installed(ids) if !ids.is_empty()));
    let installed = ws.list_installed_libraries();
    let accordion = installed
        .iter()
        .find(|l| l.machine_name == "H5P.Accordion")
        .unwrap();
    let text = installed
        .iter()
        .find(|l| l.machine_name == "H5P.AdvancedText")
        .unwrap();

    let document = ws.create_new(LibrarySet::V128).unwrap();
    let file = tmp.path().join("saved.h5p");
    let payload = SavePayload {
        main_library: format!(
            "H5P.Accordion {}.{}",
            accordion.major_version, accordion.minor_version
        ),
        params: json!({
            "panels": [{
                "title": "First",
                "content": {
                    "library": format!("H5P.AdvancedText {}.{}", text.major_version, text.minor_version),
                    "params": { "text": "<p>Some text</p>" },
                    "subContentId": "3f0c2f0e-58a5-4b0c-9f0e-000000000001"
                }
            }],
            "hTag": "h2"
        }),
        metadata: json!({ "title": "From the hub" }),
    };
    ws.save_session(&document.session_id, payload, Some(file.clone()))
        .await
        .unwrap();

    let again = ws.open_h5p(&file, LibrarySet::V128).unwrap();
    assert_eq!(again.title, "From the hub");
    let server = start_server(Arc::clone(&ws)).await.unwrap();
    for view in ["player", "editor"] {
        let url = format!("{}/view/{view}/{}", server.base_url, again.session_id);
        let page = reqwest::get(&url).await.unwrap();
        assert_eq!(page.status(), 200, "{view}");
        assert!(page.text().await.unwrap().contains("H5P.Accordion"));
    }
}
