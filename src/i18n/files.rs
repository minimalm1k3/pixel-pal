use super::{tr, Lang};

pub fn title(l: Lang) -> &'static str {
    tr(l, "Действия с файлами", "File actions")
}
pub fn hint(l: Lang) -> &'static str {
    tr(l,"Перетащи файлы на питомца, чтобы скопировать пути, сжать изображения, изменить размер или сохранить в WebP. Копии появятся рядом с оригиналами.","Drop files to copy paths, compress images, resize or convert to WebP. Copies are saved next to the originals.")
}
pub fn trash_hint(l: Lang) -> &'static str {
    if cfg!(target_os = "macos") {
        tr(
            l,
            "Отправлять файлы в Корзину после подтверждения. Отдельный JSON со скином сразу добавляется и надевается.",
            "Move files to the Trash after confirmation. A single skin JSON is added and worn right away.",
        )
    } else {
        tr(
            l,
            "Отправлять файлы в Корзину после подтверждения. Отдельный JSON со скином сразу добавляется и надевается.",
            "Move files to the Recycle Bin after confirmation. A single skin JSON is added and worn right away.",
        )
    }
}
pub fn copy(l: Lang, n: usize) -> &'static str {
    if n == 1 {
        tr(l, "Скопировать путь", "Copy path")
    } else {
        tr(l, "Скопировать пути", "Copy paths")
    }
}
pub fn compress(l: Lang) -> &'static str {
    tr(l, "Сжать копию", "Compress copy")
}
pub fn webp(l: Lang) -> &'static str {
    tr(l, "Сохранить в WebP", "Save as WebP")
}
pub fn lossless(l: Lang) -> &'static str {
    tr(l, "Без потерь", "Lossless")
}
pub fn size(l: Lang) -> &'static str {
    tr(
        l,
        "Уменьшить по длинной стороне, пикс.",
        "Resize by longest edge, px",
    )
}
pub fn time_hint(l: Lang) -> &'static str {
    tr(
        l,
        "Выбери срок или укажи дату и время",
        "Choose a delay or enter a date and time",
    )
}
pub fn count(l: Lang, n: usize) -> String {
    match l {
        Lang::Ru => format!("Выбрано файлов · {n}"),
        Lang::En => format!("Files selected · {n}"),
    }
}
pub fn trash(l: Lang) -> &'static str {
    if cfg!(target_os = "macos") {
        tr(l, "В Корзину…", "Move to Trash…")
    } else {
        tr(l, "В Корзину…", "Recycle…")
    }
}
pub fn cancel(l: Lang) -> &'static str {
    tr(l, "Отмена", "Cancel")
}
pub fn copied(l: Lang, ok: bool) -> &'static str {
    if ok {
        tr(l, "Скопировал в буфер обмена.", "Copied to clipboard.")
    } else {
        tr(
            l,
            "Не удалось открыть буфер обмена.",
            "Could not access the clipboard.",
        )
    }
}
pub fn busy(l: Lang) -> &'static str {
    tr(
        l,
        "Ещё обрабатываю предыдущие картинки. Попробуй чуть позже.",
        "Still processing images. Try again shortly.",
    )
}
pub fn error(l: Lang) -> &'static str {
    tr(
        l,
        "Не удалось сохранить копию. Проверь формат, размер и доступ к папке.",
        "Could not save a copy. Check image format, size and folder permissions.",
    )
}
pub fn saved(l: Lang, name: &str) -> String {
    match l {
        Lang::Ru => format!("Сохранил «{name}» рядом с оригиналом."),
        Lang::En => format!("Saved {name} next to the original."),
    }
}
pub fn unchanged(l: Lang, compress: bool) -> &'static str {
    if compress {
        tr(
            l,
            "Копия получилась не меньше оригинала, поэтому я её не сохранил.",
            "The copy was no smaller, so I skipped it.",
        )
    } else {
        tr(
            l,
            "Картинка уже подходит по размеру.",
            "The image already fits.",
        )
    }
}
pub fn summary(l: Lang, saved: usize, skip: usize, errors: usize) -> String {
    match l {
        Lang::Ru => {
            format!("Копий рядом с оригиналами — {saved}. Пропущено — {skip}, ошибок — {errors}.")
        }
        Lang::En => {
            format!("Saved {saved} copies beside the originals. Skipped {skip}, failed {errors}.")
        }
    }
}
