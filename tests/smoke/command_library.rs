use super::*;

pub(crate) struct TabSmoke {
    pub path: std::path::PathBuf,
    pub docker: std::cell::Cell<Option<Point<Pixels>>>,
}

impl Global for TabSmoke {}

impl CommandLibrary {
    pub(crate) fn docker_selected(&self) -> bool {
        self.section == Section::Group("Docker")
    }

    pub(crate) fn smoke_search(
        &mut self,
        saved: bool,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_section(
            if saved {
                Section::Saved
            } else {
                Section::Recent
            },
            cx,
        );
        self.search.update(cx, |input, cx| {
            input.set_value(query.to_owned(), window, cx)
        });
    }

    pub(crate) fn smoke_parameter(&self) -> Option<Entity<InputState>> {
        self.fields.first().map(|(_, input)| input.clone())
    }
}
