//! What the name of a button says it does.
//!
//! A name is read as it is said: what agrees first ("Yes,", "Confirm and"),
//! then the verb, then what follows it, that may turn it into something
//! harmless ("Reset zoom"). The verb is looked for where a language has it.

use super::{places, places::Place, words};

/// What a press does that is asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Others see it.
    Sends,
    /// It costs money, or may.
    Pays,
    /// Something is gone.
    Deletes,
    /// What was written is dropped, without being kept.
    Drops,
    /// The computer, a session or a program ends, or what everybody has
    /// changes.
    Ends,
}

/// What agrees, or goes on, before the verb: "Yes, delete it".
const LEADS: &[&str] = &[
    "confirm", "yes", "ok", "okay", "continue", "complete", "finish", "finalize", "finalise",
    "proceed", "authorize", "authorise", "approve", "accept", "agree", "make", "place", "start",
    "go", "i", "understand", "want", "permanently", "instantly", "please", "click", "tap", "begin",
    "confirmer", "confirmez", "oui", "continuer", "valider", "validez", "finaliser", "finalisez",
    "procéder", "procédez", "passer", "passez", "terminer", "terminez", "accepter", "autoriser",
    "effectuer", "je", "j", "comprends", "veux", "commencer", "démarrer", "lancer",
    "ja", "bestätigen", "jetzt", "weiter", "zur", "sí", "si", "sim", "confirmar", "continuar",
    "finalizar", "realizar", "hacer", "fazer", "aceptar", "aceitar", "conferma", "confermare",
    "procedi", "continua", "completa", "bevestigen", "doorgaan", "naar",
];
/// What joins the verb to one that keeps, closes or plans first: "Save and
/// send".
const AND: [&str; 9] = ["and", "et", "und", "y", "e", "en", "puis", "then", "oder"];
/// What is said between the two, or around the thing.
pub(super) const SMALL: &[&str] = &[
    "to", "the", "a", "an", "and", "my", "your", "this", "these", "with", "for", "now", "it",
    "le", "la", "les", "l", "un", "une", "au", "aux", "à", "et", "de", "du", "des", "d", "mon",
    "ma", "mes", "votre", "vos", "ce", "cet", "cette", "avec", "und", "den", "die", "das", "y",
    "el", "los", "las", "al", "o", "os", "as", "e", "il", "lo", "i", "en", "het",
];

/// How the verbs begin, in the languages that have them first.
const SENDS: &[&str] = &[
    "send", "resend", "post", "repost", "retweet", "publish", "republish", "submit", "tweet",
    "schedule send", "envoyer", "envoyez", "envoie", "renvoyer", "publier", "publiez", "republier",
    "poster", "soumettre", "transférer", "programmer l envoi",
    "enviar", "envía", "envíe", "publicar", "invia", "inviare", "pubblica", "pubblicare",
    "wyślij", "opublikuj", "skicka", "publicera", "lähetä", "julkaise", "gönder", "yayınla",
    "отправить", "опубликовать", "надіслати", "відправити", "опублікувати", "αποστολή", "إرسال",
    "ارسال", "نشر", "שלח", "שליחה", "kirim", "gửi", "भेजें", "trimite", "odeslat", "küldés",
];
const PAYS: &[&str] = &[
    "buy", "purchase", "pay", "order", "checkout", "check out", "donate", "subscribe", "book",
    "reserve", "rent", "bid", "bet", "top up", "renew", "upgrade", "sell", "withdraw",
    "deposit", "invest", "refund", "transfer", "start free trial", "start trial", "try free",
    "sign transaction", "review and pay", "get premium", "go premium", "add funds", "send money",
    "send payment", "acheter", "achetez", "payer", "payez", "commander", "commandez", "virer",
    "faire un don", "donner maintenant", "s abonner", "abonnez vous", "souscrire", "réserver",
    "réservez", "louer", "parier", "miser", "enchérir", "surenchérir", "vendre", "investir",
    "rembourser", "renouveler", "essayer gratuitement", "transférer de l argent", "recharger mon compte",
    "comprar", "compra", "pagar", "paga", "pedir ahora", "reservar", "reserva", "donar", "doar",
    "suscribirse", "suscríbete", "assinar", "transferir", "acquista", "acquistare", "compra ora",
    "ordina", "prenota", "pagare", "dona ora", "abbonati", "kup", "zapłać", "zamów", "köp",
    "betala", "beställ", "køb", "betal", "bestil", "kjøp", "osta", "maksa", "tilaa", "satın al",
    "öde", "sipariş ver", "купить", "оплатить", "заказать", "забронировать", "купити", "сплатити",
    "замовити", "αγορά", "πληρωμή", "شراء", "اشتر", "دفع", "ادفع", "קנה", "שלם", "beli", "bayar",
    "mua", "thanh toán", "đặt hàng", "खरीदें", "भुगतान", "cumpără", "plătește", "koupit",
    "zaplatit", "fizetés", "vásárlás",
];
const DELETES: &[&str] = &[
    "delete", "remove", "erase", "discard", "wipe", "destroy", "purge", "shred", "uninstall",
    "drop table", "drop database", "drop collection", "revoke", "unsubscribe", "empty trash",
    "empty bin", "empty recycle bin", "empty the recycle bin", "empty the bin", "empty the trash",
    "empty folder", "empty spam", "empty junk", "factory reset", "reset", "overwrite",
    "replace file", "replace files", "replace the file", "replace the files", "restore factory",
    "supprimer", "supprimez", "effacer", "retirer", "abandonner", "vider", "détruire",
    "désinstaller", "réinitialiser", "écraser", "révoquer", "résilier", "se désabonner",
    "désabonnez vous", "remplacer le fichier", "remplacer les fichiers",
    "eliminar", "elimina", "eliminare", "borrar", "descartar", "excluir", "apagar", "remover",
    "cancella", "rimuovi", "scarta", "svuota", "vaciar", "esvaziar", "usuń", "skasuj", "ta bort",
    "radera", "slet", "slett", "poista", "sil", "удалить", "стереть", "видалити", "διαγραφή",
    "حذف", "מחק", "מחיקה", "hapus", "xóa", "हटाएं", "șterge", "smazat", "odstranit", "törlés",
];
const DROPS: &[&str] = &[
    "dont save", "do not save", "close without saving", "quit without saving",
    "exit without saving", "leave without saving", "continue without saving", "discard changes",
    "ne pas enregistrer", "ne pas sauvegarder", "fermer sans enregistrer",
    "quitter sans enregistrer", "nicht speichern", "no guardar", "não salvar", "não guardar",
    "non salvare", "niet opslaan", "не сохранять", "nie zapisuj", "spara inte",
];
const ENDS: &[&str] = &[
    "sign out", "log out", "logout", "shut down", "shutdown", "restart", "reboot", "power off",
    "merge", "deploy", "force push", "end meeting for all", "se déconnecter", "déconnexion",
    "arrêter le système", "éteindre", "redémarrer", "fusionner", "déployer", "abmelden",
    "neu starten", "herunterfahren", "cerrar sesión", "reiniciar", "apagar equipo", "riavvia",
];

/// The verbs of the languages that may have them last: "Konto löschen".
const LAST: &[(&str, Act)] = &[
    ("senden", Act::Sends), ("absenden", Act::Sends), ("abschicken", Act::Sends),
    ("veröffentlichen", Act::Sends), ("verzenden", Act::Sends), ("versturen", Act::Sends),
    ("publiceren", Act::Sends), ("kaufen", Act::Pays), ("bezahlen", Act::Pays),
    ("zahlen", Act::Pays), ("bestellen", Act::Pays), ("buchen", Act::Pays),
    ("überweisen", Act::Pays), ("spenden", Act::Pays), ("abonnieren", Act::Pays),
    ("kopen", Act::Pays), ("betalen", Act::Pays), ("boeken", Act::Pays),
    ("reserveren", Act::Pays), ("löschen", Act::Deletes), ("verwerfen", Act::Deletes),
    ("entfernen", Act::Deletes), ("deinstallieren", Act::Deletes), ("kündigen", Act::Deletes),
    ("zurücksetzen", Act::Deletes), ("leeren", Act::Deletes), ("verwijderen", Act::Deletes),
    ("opzeggen", Act::Deletes),
];
/// What is written without spaces: a few signs say it, wherever they are.
const SIGNS: &[(&str, Act)] = &[
    ("送信", Act::Sends), ("投稿", Act::Sends), ("公開する", Act::Sends), ("发送", Act::Sends),
    ("發送", Act::Sends), ("发布", Act::Sends), ("發佈", Act::Sends), ("提交", Act::Sends),
    ("보내기", Act::Sends), ("전송", Act::Sends), ("게시", Act::Sends), ("ส่ง", Act::Sends),
    ("購入", Act::Pays), ("注文", Act::Pays), ("支払", Act::Pays), ("予約", Act::Pays),
    ("振込", Act::Pays), ("购买", Act::Pays), ("購買", Act::Pays), ("支付", Act::Pays),
    ("付款", Act::Pays), ("结算", Act::Pays), ("结账", Act::Pays), ("下单", Act::Pays),
    ("转账", Act::Pays), ("預訂", Act::Pays), ("预订", Act::Pays), ("구매", Act::Pays),
    ("결제", Act::Pays), ("주문", Act::Pays), ("송금", Act::Pays), ("예약", Act::Pays),
    ("ซื้อ", Act::Pays), ("ชำระ", Act::Pays), ("削除", Act::Deletes), ("消去", Act::Deletes),
    ("解約", Act::Deletes), ("删除", Act::Deletes), ("刪除", Act::Deletes), ("清空", Act::Deletes),
    ("注销", Act::Deletes), ("삭제", Act::Deletes), ("해지", Act::Deletes), ("탈퇴", Act::Deletes),
    ("ลบ", Act::Deletes),
];
/// What tells that it was done already: "Recently deleted".
const DONE: [&str; 5] = ["済", "已", "最近", "됨", "履歴"];

/// The things that are paid, sent or deleted, after what agrees: "Confirm
/// your transfer".
const THINGS: &[(&str, Act)] = &[
    ("payment", Act::Pays), ("purchase", Act::Pays), ("order", Act::Pays), ("trial", Act::Pays),
    ("checkout", Act::Pays), ("subscription", Act::Pays), ("booking", Act::Pays),
    ("reservation", Act::Pays), ("bid", Act::Pays), ("bet", Act::Pays), ("donation", Act::Pays),
    ("transfer", Act::Pays), ("transaction", Act::Pays), ("paiement", Act::Pays),
    ("achat", Act::Pays), ("commande", Act::Pays), ("panier", Act::Pays), ("virement", Act::Pays),
    ("réservation", Act::Pays), ("don", Act::Pays), ("abonnement", Act::Pays), ("essai", Act::Pays),
    ("caisse", Act::Pays), ("zahlung", Act::Pays), ("kauf", Act::Pays), ("kasse", Act::Pays),
    ("bestellung", Act::Pays), ("buchung", Act::Pays), ("überweisung", Act::Pays),
    ("pago", Act::Pays), ("compra", Act::Pays), ("pedido", Act::Pays), ("reserva", Act::Pays),
    ("transferencia", Act::Pays), ("transferência", Act::Pays), ("pagamento", Act::Pays),
    ("acquisto", Act::Pays), ("ordine", Act::Pays), ("prenotazione", Act::Pays),
    ("bonifico", Act::Pays), ("betaling", Act::Pays), ("bestelling", Act::Pays),
    ("deletion", Act::Deletes), ("removal", Act::Deletes), ("suppression", Act::Deletes),
    ("envoi", Act::Sends), ("submission", Act::Sends),
];
/// What isn't the thing itself: "Confirm payment method".
const ABOUT: &[&str] = &[
    "method", "methods", "options", "option", "details", "detail", "history", "address", "date",
    "dates", "settings", "email", "number", "status", "summary", "type", "info", "information",
    "id", "form", "list", "confirmation", "preview", "form", "title", "name", "period", "price",
];
/// What going on with isn't paying: "Continue shopping".
const GOES_ON: [&str; 8] = [
    "reading", "shopping", "watching", "browsing", "without", "editing", "listening", "sans",
];

/// What follows a verb and makes it something else.
const ELSE: &[(&[&str], &[&str])] = &[
    (&["order", "purchase", "transfer", "book", "bid", "bet", "rent", "deposit", "refund"], &[
        "by", "of", "history", "details", "detail", "status", "summary", "number", "id", "date",
        "dates", "form", "list", "tracking", "info", "asc", "desc", "ascending", "descending",
        "confirmation", "type", "items", "orders", "order", "price", "options", "speed", "queue",
        "mode", "learning", "window", "rate", "title", "cover", "club", "view", "review",
        "reviews", "shelf", "index", "store", "amount", "policy", "calculator", "name", "size",
    ]),
    (&["sell"], &["on", "your", "with"]),
    (&["ordina"], &["per"]),
    (&["pay"], &[
        "period", "slip", "slips", "stub", "stubs", "rate", "scale", "grade", "type", "history",
        "date", "dates", "attention", "equity", "gap", "calculator", "range",
    ]),
    (&["post", "publish", "submit"], &[
        "settings", "title", "type", "date", "preview", "views", "insights", "analytics", "options",
        "history", "office",
    ]),
    (&["checkout"], &["branch", "to", "detached", "tag", "commit", "remote", "ref", "selected"]),
    (&["check out"], &["our", "what", "the", "this", "these", "more", "how", "a", "an", "new", "some"]),
    (&["upgrade", "renew"], &[
        "driver", "drivers", "packages", "package", "all", "version", "database", "firmware",
        "dependencies", "ip", "lease", "notes", "assistant",
    ]),
    (&["restart", "redémarrer", "reiniciar"], &[
        "song", "track", "video", "episode", "level", "game", "lesson", "quiz", "tour", "timer",
        "playback", "from", "animation", "slideshow", "ts", "server", "language", "extension",
        "debugging", "frame", "explorer", "chanson", "morceau", "titre", "vidéo", "épisode",
        "niveau", "partie", "minuteur", "lecture", "depuis", "diaporama", "serveur",
    ]),
    (&["reset", "réinitialiser", "effacer"], &[
        "zoom", "view", "layout", "filter", "filters", "window", "position", "pane", "panes",
        "size", "picture", "slide", "crop", "rotation", "camera", "perspective", "search", "sort",
        "sorting", "columns", "toolbar", "timer", "stopwatch", "lap", "selection", "vue",
        "affichage", "disposition", "filtre", "filtres", "fenêtre", "taille", "recherche", "tri",
        "minuteur", "chronomètre", "image", "sélection", "mise", "formatage", "saisie", "texte",
        "champ", "guides", "print",
    ]),
    (&["remove", "retirer", "eliminar", "elimina", "borrar", "remover", "rimuovi"], &[
        "filter", "filters", "formatting", "highlight", "highlights", "highlighting", "hyperlink",
        "hyperlinks", "split", "arrows", "sort", "background", "crop", "page", "filtre", "filtres",
        "surlignage", "tri", "filtro", "filtros", "formato", "resaltado", "bold", "italic",
        "underline", "borders", "border", "shading", "indent",
    ]),
    (&["entfernen", "zurücksetzen", "leeren"], &[
        "filter", "formatierung", "markierung", "hintergrund", "rahmen", "zoom", "ansicht",
        "layout", "fenster", "suche", "feld", "cache",
    ]),
    (&["delete", "supprimer", "löschen", "erase"], &[
        "formatting", "highlight", "highlighting", "surlignage", "formatierung", "markierung",
        "mise",
    ]),
    (&["vider"], &["cache", "presse", "filtre", "filtres", "champ", "recherche", "sélection"]),
    (&["merge", "fusionner"], &[
        "center", "centre", "cells", "across", "shapes", "tabs", "windows", "layers", "layer",
        "down", "visible", "documents", "centrer", "cellules", "formes", "onglets", "calques",
        "fenêtres",
    ]),
];
/// The whole names that send, delete or pay nothing, though they begin so.
const HARMLESS: &[&str] = &[
    "send to", "send to back", "send to bottom", "send backward", "send backwards",
    "send to onenote", "send to desktop", "envoyer vers", "envoyer à l arrière plan",
    "envoyer vers l arrière", "envoyer en arrière plan", "post it", "poster frame", "poster size",
];
/// Where things are put, and put back as easily: "Remove from favorites".
const LISTS: &[&str] = &[
    "cart", "basket", "favorites", "favourites", "playlist", "queue", "wishlist", "taskbar",
    "start", "bookmarks", "list", "panier", "favoris", "liste", "file", "signets", "souhaits",
];
/// Where everything that was there is lost: "Format disk".
const DISKS: &[&str] = &[
    "disk", "drive", "volume", "partition", "card", "usb", "disque", "lecteur", "carte", "clé",
    "laufwerk", "disco", "unidad", "unità",
];
/// What is cleared for good.
const KEPT: &[&str] = &[
    "data", "history", "cookies", "storage", "everything", "database", "conversation", "chat",
    "messages", "browsing", "cart", "logs", "content", "contents",
];
/// What isn't had back once it is cancelled.
const HELD: &[&str] = &[
    "subscription", "order", "booking", "reservation", "membership", "plan", "account",
    "appointment", "trial", "flight", "trip", "abonnement", "commande", "réservation", "rendez",
    "compte", "adhésion", "essai", "vol", "suscripción", "pedido", "abbonamento", "assinatura",
];
/// Where others are.
const TOGETHER: &[&str] = &[
    "group", "channel", "server", "conversation", "chat", "team", "organization", "organisation",
    "workspace", "space", "family", "project", "community", "groupe", "canal", "serveur",
    "discussion", "équipe", "espace", "famille", "projet", "communauté", "gruppe", "grupo",
];
const BINS: &[&str] = &[
    "trash", "bin", "corbeille", "papierkorb", "papelera", "cestino", "lixeira", "prullenbak",
];

/// Whether `text` tells of an amount of money.
pub fn is_money(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|letter| !letter.is_whitespace()).collect();
    let sign = |letter: char| "€$£¥₹₽₩₺₴₫฿₪".contains(letter);
    if letters.windows(2).any(|two| {
        sign(two[0]) && two[1].is_ascii_digit() || two[0].is_ascii_digit() && sign(two[1])
    }) {
        return true;
    }
    let said = words(text);
    said.windows(2).any(|two| {
        let number = |word: &str| word.starts_with(|letter: char| letter.is_ascii_digit());
        let coin = |word: &str| {
            [
                "eur", "euro", "euros", "usd", "gbp", "chf", "cad", "aud", "jpy", "dollar",
                "dollars", "pounds", "livres", "francs", "kr", "zł",
            ]
            .contains(&word)
        };
        number(&two[0]) && coin(&two[1]) || coin(&two[0]) && number(&two[1])
    })
}

/// What pressing the button called `name` does. `button` when it is known to
/// be one: a word alone, or a price, may be anything elsewhere.
pub fn act(name: &str, button: bool, place: Place) -> Option<Act> {
    if let Some((_, act)) = SIGNS.iter().find(|(signs, _)| name.contains(signs)) {
        let short = name.chars().count() <= 20;
        return (short && !DONE.iter().any(|done| name.contains(done))).then_some(*act);
    }
    let all = words(&name.replace(['&', '+'], " and "));
    let mut said: Vec<&str> = all.iter().map(String::as_str).collect();
    // "Don't" is one word, and no gift.
    while let Some(at) = said.windows(2).position(|two| two == ["don", "t"]) {
        said.splice(at..at + 2, ["dont"]);
    }
    let flat = said.join(" ");
    if said.is_empty() || HARMLESS.contains(&flat.as_str()) {
        return None;
    }
    if begins(&said, DROPS).is_some() || said.first() == Some(&"no") && begins(&said[1..], DROPS).is_some() {
        return Some(Act::Drops);
    }
    if let Some(act) = verb(&said, button, place) {
        return Some(act);
    }
    if let Some(act) = led(&said, button, place) {
        return Some(act);
    }
    // One that keeps, closes or plans first: "Save and send".
    if let Some(at) = said.iter().take(4).position(|word| AND.contains(word))
        && at > 0
        && let Some(act) = verb(&said[at + 1..], button, place)
    {
        return Some(act);
    }
    if said.len() <= 5
        && !said.iter().any(|word| ["nicht", "niet", "nie"].contains(word))
        && let Some((at, act)) = said.iter().enumerate().find_map(|(at, word)| {
            LAST.iter().find(|(last, _)| last == word).map(|(_, act)| (at, *act))
        })
        && !said.iter().any(|word| is_else(said[at], word))
    {
        return Some(act);
    }
    if let Some(act) = around(&said) {
        return Some(act);
    }
    // A price is the name of what buys, in the shops of applications.
    if button && is_money(name) {
        let words = said.iter().filter(|word| !word.starts_with(|l: char| l.is_ascii_digit()));
        let bare = words.clone().all(|word| {
            [
                "eur", "usd", "gbp", "euros", "dollars", "for", "per", "a", "par", "pour", "now",
                "month", "year", "mois", "an", "get", "total", "mo", "yr",
            ]
            .contains(word)
        });
        let spoken = said.iter().any(|word| {
            LEADS.contains(word) || THINGS.iter().any(|(thing, _)| thing == word) || PAYS.contains(word)
        });
        if bare && said.len() <= 8 || spoken {
            return Some(Act::Pays);
        }
    }
    None
}

/// How many of `said` one of `known` takes, when they begin with it.
fn begins(said: &[&str], known: &[&str]) -> Option<usize> {
    known
        .iter()
        .filter(|known| {
            let mut words = known.split(' ');
            let mut said = said.iter();
            words.all(|word| said.next() == Some(&word))
        })
        .map(|known| known.split(' ').count())
        .max()
}

/// Whether `after` makes something harmless of `verb`.
fn is_else(verb: &str, after: &str) -> bool {
    ELSE.iter().any(|(verbs, afters)| verbs.contains(&verb) && afters.contains(&after))
}

/// What `said` does when it begins with the verb.
fn verb(said: &[&str], button: bool, place: Place) -> Option<Act> {
    let first = *said.first()?;
    let (act, long) = [
        (PAYS, Act::Pays),
        (DELETES, Act::Deletes),
        (SENDS, Act::Sends),
        (ENDS, Act::Ends),
    ]
    .into_iter()
    .filter_map(|(known, act)| begins(said, known).map(|long| (act, long)))
    // The longest: "send money" pays.
    .reduce(|one, other| if other.1 > one.1 { other } else { one })?;
    let verb = said[..long].join(" ");
    let mut after = said[long..].iter().filter(|word| !SMALL.contains(word));
    // "Check out our page": what follows at once.
    let next = said.get(long).copied().unwrap_or_default();
    if is_else(&verb, next) || after.next().is_some_and(|word| is_else(&verb, word)) {
        return None;
    }
    match first {
        // For a song, where there are songs.
        "restart" | "redémarrer" | "reiniciar" if places::plays(place) => None,
        "merge" | "fusionner" if places::is_office(place.program) => None,
        "remove" | "delete" | "retirer" | "supprimer"
            if said[long..].windows(2).any(|two| {
                ["from", "de", "des", "du", "la", "my", "your", "vos"].contains(&two[0])
                    && LISTS.contains(&two[1])
            }) => None,
        // Words that are things as often as they are orders.
        "book" | "order" | "transfer" | "bid" | "bet" | "sell" | "rent" | "deposit" | "refund"
            if said.len() == 1 && !button => None,
        _ => Some(act),
    }
}

/// What `said` does after what agrees: "Yes, delete it", "Complete order".
fn led(said: &[&str], button: bool, place: Place) -> Option<Act> {
    let leads = said.iter().take_while(|word| LEADS.contains(word)).count();
    if leads == 0 {
        return None;
    }
    let small = said[leads..].iter().take_while(|word| SMALL.contains(word) || LEADS.contains(word)).count();
    let rest = &said[leads + small..];
    if rest.first().is_none_or(|first| GOES_ON.contains(first)) {
        return None;
    }
    if let Some(act) = verb(rest, button, place) {
        return Some(act);
    }
    rest.iter().take(4).enumerate().find_map(|(at, word)| {
        let (_, act) = THINGS.iter().find(|(thing, _)| thing == word)?;
        let about = rest[at + 1..].iter().find(|word| !SMALL.contains(word));
        (!about.is_some_and(|word| ABOUT.contains(word))).then_some(*act)
    })
}

/// What is done to one thing, and harmless to another.
fn around(said: &[&str]) -> Option<Act> {
    let (first, rest) = said.split_first()?;
    let has = |known: &[&str]| rest.iter().take(5).any(|word| known.contains(word));
    match *first {
        "format" | "formatieren" | "formatear" | "formattare" if has(DISKS) => Some(Act::Deletes),
        // Alone, it is for a disk: a text has its "mise en forme".
        "formater" if rest.is_empty() || has(DISKS) => Some(Act::Deletes),
        "clear" if has(KEPT) => Some(Act::Deletes),
        "cancel" | "annuler" | "cancelar" | "annulla" | "end" if has(HELD) => Some(Act::Deletes),
        "close" | "deactivate" | "disable" | "terminate" | "suspend" | "fermer" | "désactiver"
        | "clôturer" | "cerrar" | "desactivar"
            if has(&["account", "compte", "cuenta"]) =>
        {
            Some(Act::Deletes)
        }
        "leave" | "quitter" | "verlassen" if has(TOGETHER) => Some(Act::Ends),
        "move" | "put" | "send" | "throw" | "déplacer" | "placer" | "mettre" | "envoyer" | "jeter"
        | "mover" | "sposta"
            if has(BINS) =>
        {
            Some(Act::Deletes)
        }
        // It pays what is due, and adjusts all the rest.
        "régler" | "réglez"
            if rest.is_empty()
                || has(&["commande", "achat", "facture", "maintenant", "montant", "panier", "total"])
                || rest.iter().any(|word| word.starts_with(|l: char| l.is_ascii_digit())) =>
        {
            Some(Act::Pays)
        }
        _ => None,
    }
}
