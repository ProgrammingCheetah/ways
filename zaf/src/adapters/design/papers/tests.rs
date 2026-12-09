use super::*;
use crate::fakes::FakeDesign;

fn staged() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    fs::write(dir.path().join("objectives.md"), "Ship it.\n").expect("objectives");
    fs::write(dir.path().join("design.md"), "The design.\n").expect("design");
    fs::write(dir.path().join("notes.txt"), "not a paper\n").expect("other");
    dir
}

#[test]
fn each_staged_paper_is_a_current_release_page() {
    let dir = staged();

    let design = PapersDesign::new(dir.path());

    let ids: Vec<String> = design
        .index()
        .expect("index")
        .iter()
        .map(|(id, status, _)| format!("{id} {status}"))
        .collect();
    assert_eq!(
        ids,
        ["release-design current", "release-objectives current"]
    );
    let page = design
        .page(&"release-design".parse().expect("id"))
        .expect("page");
    assert_eq!(page.text, "The design.\n");
}

#[test]
fn a_run_folder_with_no_papers_holds_no_page() {
    let dir = tempfile::tempdir().expect("temp dir");
    let design = PapersDesign::new(dir.path().join("papers"));

    assert!(design.index().expect("index").is_empty());
    let error = design
        .page(&"release-design".parse().expect("id"))
        .expect_err("no page");
    assert!(matches!(error, PortError::NotFound(_)), "{error:?}");
}

#[test]
fn the_project_pages_come_first_and_the_papers_fill_the_rest() {
    let dir = staged();
    let project = FakeDesign::default();
    project.add_page(Page {
        id: "solid".parse().expect("id"),
        title: "SOLID".to_owned(),
        status: PageStatus::Current,
        text: "Ports.\n".to_owned(),
    });

    let design = WithPapers::new(Box::new(project), PapersDesign::new(dir.path()));

    let ids: Vec<String> = design
        .index()
        .expect("index")
        .into_iter()
        .map(|(id, ..)| id.to_string())
        .collect();
    assert_eq!(ids, ["release-design", "release-objectives", "solid"]);
    assert_eq!(
        design
            .status(&"release-objectives".parse().expect("id"))
            .expect("status"),
        PageStatus::Current
    );
    assert!(design.page(&"solid".parse().expect("id")).is_ok());
}
