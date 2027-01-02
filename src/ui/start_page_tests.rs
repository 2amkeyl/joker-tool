use super::*;

#[test]
fn opens_on_the_picked_page_or_home_when_it_cant_show() {
    for (key, page) in START_PAGES {
        assert_eq!(start_choice(key), page, "{key}");
    }
    assert_eq!(start_choice(""), Page::Home);
    assert_eq!(start_choice("nowhere"), Page::Home);
    let lib = |t| Page::Library(t);
    assert_eq!(start_page(&lib(LibTab::Playlists)), lib(LibTab::Playlists));
    assert_eq!(start_page(&Page::Explore), Page::Explore);
}
