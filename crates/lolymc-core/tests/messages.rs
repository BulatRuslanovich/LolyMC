//! Own process so the English locale does not affect unrelated tests.
use lolymc_core::{content::Kind, i18n, tr};

#[test]
fn language_changes_preserve_names_and_bind_variables_by_name() {
    let root = "/Мои игры/one";
    let error = "example";
    for english in [false, true, false] {
        i18n::set_english(english);
        assert_eq!(
            Kind::ResourcePack.title(),
            if english {
                "Resource packs"
            } else {
                "Ресурспаки"
            }
        );
        let status = tr!(transfer_copy_saved_in_could_not, [root, error]);
        assert_eq!(
            status,
            if english {
                "Copy saved in /Мои игры/one. Could not update library. example"
            } else {
                "Копия сохранена в /Мои игры/one. Не удалось обновить библиотеку. example"
            }
        );
        let total = 8;
        let done = 3;
        assert!(tr!(installer_checking_files, [total, done]).ends_with("3 / 8"));
    }
}
