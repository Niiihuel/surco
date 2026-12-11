use gpui_kit::Global;
use surco_engine::{i18n::Language, state::Entry};

use crate::ui::text;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Category {
    #[default]
    All,
    Wrapped,
    Music,
    Mixes,
    Artists,
}

impl Global for Category {}

impl Category {
    pub(super) fn includes(self, category: Self) -> bool {
        self == Self::All || self == category
    }

    pub(super) fn for_entry(entry: &Entry) -> Self {
        match entry {
            Entry::Album(_) => Self::Music,
            Entry::Artist(_) => Self::Artists,
        }
    }

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::All => "home-filter-all",
            Self::Wrapped => "home-filter-wrapped",
            Self::Music => "home-filter-music",
            Self::Mixes => "home-filter-mixes",
            Self::Artists => "home-filter-artists",
        }
    }

    pub(super) fn label(self, language: Language) -> &'static str {
        match self {
            Self::All => text("common-all"),
            Self::Wrapped => text("wrapped-name"),
            Self::Artists => text("common-artists"),
            Self::Music => match language {
                Language::Spanish => "Música",
                Language::English => "Music",
            },
            // Both locales use “mixes” in the Home shelf heading.
            Self::Mixes => "Mixes",
        }
    }
}

#[derive(Default)]
pub(super) struct Available {
    pub wrapped: bool,
    pub music: bool,
    pub mixes: bool,
    pub artists: bool,
}

impl Available {
    pub(super) fn categories(&self) -> impl Iterator<Item = Category> {
        [
            Some(Category::All),
            self.wrapped.then_some(Category::Wrapped),
            self.music.then_some(Category::Music),
            self.mixes.then_some(Category::Mixes),
            self.artists.then_some(Category::Artists),
        ]
        .into_iter()
        .flatten()
    }

    pub(super) fn selection(&self, requested: Category) -> Category {
        self.categories()
            .find(|category| *category == requested)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::{Available, Category};
    use Category::{All, Artists, Mixes, Music, Wrapped};

    #[test]
    fn categories_only_offer_content_present_in_home() {
        assert_eq!(Available::default().categories().collect::<Vec<_>>(), [All]);
        let home = Available {
            wrapped: false,
            music: true,
            mixes: false,
            artists: true,
        };
        assert_eq!(home.categories().collect::<Vec<_>>(), [All, Music, Artists]);
        assert_eq!(home.selection(Mixes), All);
        assert_eq!(home.selection(Artists), Artists);
        assert_eq!(home.selection(All), All);
        assert_eq!(home.selection(Wrapped), All);
    }

    #[test]
    fn wrapped_pill_sits_second_and_hides_every_shelf() {
        let home = Available {
            wrapped: true,
            music: true,
            mixes: true,
            artists: true,
        };
        assert_eq!(
            home.categories().collect::<Vec<_>>(),
            [All, Wrapped, Music, Mixes, Artists]
        );
        assert_eq!(home.selection(Wrapped), Wrapped);
        assert!(!Wrapped.includes(Music));
        assert!(!Wrapped.includes(Mixes));
        assert!(!Wrapped.includes(Artists));
    }

    #[test]
    fn categories_isolate_shelves_and_all_restores_all_of_them() {
        for category in [Music, Mixes, Artists] {
            for shelf in [Music, Mixes, Artists] {
                assert_eq!(category.includes(shelf), category == shelf);
                assert!(All.includes(shelf));
            }
        }
    }
}
