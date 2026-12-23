//! A button without a name that can be read, pressed by its place: what is
//! written around it is all that tells what it may do.
//!
//! Most of those play, close or open something: it is asked about only where
//! money is about to go, or an account.

use super::{is_money, only_draws, places::Place, words};

/// What is written this near, in points, is about what is there.
const NEAR: i32 = 130;
/// This near, an amount is its own.
const CLOSE: i32 = 60;
/// What is written this near is of the same part of a page.
const PAGE: i32 = 420;
/// More amounts than this are a list, or a shop: none of them is about to be
/// paid.
const FEW: usize = 2;
/// More words than this are a sentence, of an article most often.
const LONG: usize = 8;

/// What only a page where something is paid or ordered says.
const PAYS: &[&str] = &[
    "secure checkout", "payment method", "payment details", "payment information",
    "order summary", "review your order", "place order", "place your order", "complete your order",
    "complete your purchase", "card number", "name on card", "cvc", "cvv",
    "billing address", "amount due", "total due", "order total",
    "mode de paiement", "moyen de paiement", "paiement sécurisé", "informations de paiement",
    "récapitulatif de la commande", "récapitulatif de votre commande", "résumé de la commande",
    "finaliser la commande", "finaliser votre commande", "passer la commande", "passer commande",
    "valider la commande", "numéro de carte", "numéro de la carte", "cryptogramme",
    "adresse de facturation", "total à payer", "montant à payer",
    "zahlungsart", "zahlungsmethode", "kartennummer", "bestellübersicht", "método de pago",
    "número de tarjeta", "resumen del pedido", "metodo di pagamento", "numero di carta",
    "riepilogo ordine", "método de pagamento", "número do cartão",
];
/// The same where an account ends.
const CLOSES: &[&str] = &[
    "close your account", "close my account", "close this account", "delete your account",
    "delete my account", "delete this account", "permanently delete", "deactivate your account",
    "cancel your subscription", "cancel your membership", "fermer votre compte",
    "fermer mon compte", "fermeture du compte", "fermeture de votre compte", "clôturer mon compte",
    "clôturer votre compte", "clôture du compte", "supprimer votre compte", "supprimer mon compte",
    "supprimer définitivement", "suppression du compte", "résilier votre abonnement",
    "résilier mon abonnement", "konto löschen", "konto schließen", "eliminar tu cuenta",
    "eliminar mi cuenta", "cerrar la cuenta", "elimina account", "excluir conta",
];
/// The titles of those pages, which say nothing else.
const TITLES: &[&str] = &[
    "checkout", "secure checkout", "payment", "secure payment", "confirm payment", "place order",
    "place your order", "review order", "review your order", "confirm order", "complete purchase",
    "paiement", "paiement sécurisé", "confirmer le paiement", "commande", "votre commande",
    "ma commande", "passer commande", "validation de la commande", "finaliser la commande",
    "kasse", "bezahlen", "zahlung", "pago", "tramitar pedido", "pagamento", "finalizar compra",
    "close account", "close your account", "delete account", "delete your account",
    "fermer le compte", "fermer mon compte", "clôture du compte", "supprimer le compte",
    "supprimer mon compte", "suppression du compte",
];
/// What makes an amount one to pay.
const COSTS: &[&str] = &[
    "total", "subtotal", "pay", "buy", "purchase", "price", "due", "order", "donate", "donation",
    "subscribe", "month", "year", "tip", "fee", "transfer", "bid", "stake", "charged", "billed",
    "payer", "régler", "acheter", "achat", "prix", "commande", "un don", "abonnement",
    "mois", "pourboire", "frais", "virement", "montant", "débité", "prélevé", "mise",
    "gesamt", "summe", "preis", "kaufen", "importe", "precio", "comprar", "totale", "prezzo",
    "preço",
];
/// What makes it one that they have.
const OWNED: &[&str] = &[
    "balance", "available", "income", "revenue", "earned", "savings", "solde", "disponible",
    "revenus", "épargne", "gagné", "kontostand", "guthaben", "saldo",
];
/// What is written around a place that is pressed, how far from it, in points,
/// and what: `None` when nothing says that it may pay, order, or close an
/// account. Else what does.
pub fn beside(around: &[(i32, &str)], place: Place) -> Option<String> {
    if only_draws(place) {
        return None;
    }
    let mut around: Vec<_> = around.iter().filter(|(far, _)| *far <= PAGE).collect();
    around.sort_by_key(|(far, _)| *far);
    let says = |text: &str, known: &[&str]| {
        let said = words(text);
        let flat = format!(" {} ", said.join(" "));
        said.len() <= LONG && known.iter().any(|known| flat.contains(&format!(" {known} ")))
    };
    let of_a_page = around.iter().find(|(_, text)| says(text, PAYS) || says(text, CLOSES));
    if let Some((_, text)) = of_a_page {
        return Some(text.trim().into());
    }
    // One part of the title says all of it: "Checkout - A shop".
    let titled = place
        .title
        .split(['-', '–', '—', '|', '·', ':'])
        .find(|part| TITLES.contains(&words(part).join(" ").as_str()));
    if let Some(title) = titled {
        return Some(title.trim().into());
    }
    let amounts: Vec<_> = around.iter().filter(|(_, text)| is_money(text)).collect();
    let (far, amount) = amounts.first().filter(|(far, _)| *far <= NEAR)?;
    let near = || around.iter().filter(|(far, _)| *far <= NEAR);
    if near().any(|(_, text)| says(text, OWNED)) {
        return None;
    }
    match near().find(|(_, text)| says(text, COSTS)) {
        Some((_, costs)) if costs == amount => Some(amount.trim().into()),
        Some((_, costs)) => Some(format!("{} {}", costs.trim(), amount.trim())),
        None => (*far <= CLOSE && amounts.len() <= FEW).then(|| amount.trim().into()),
    }
}

/// Whether `text` only says that an amount is beside it.
pub fn is_a_total(text: &str) -> bool {
    let said = words(text);
    let totals = ["total", "subtotal", "due", "montant", "gesamt", "summe", "importe", "totale"];
    said.len() <= 4 && said.iter().any(|word| totals.contains(&word.as_str()))
}

/// Whether the user, who said yes to `asked`, agreed to press what `around` is
/// beside: it was about the same account, or about paying.
pub fn agreed(asked: &str, around: &str) -> bool {
    let (asks, around) = (words(asked), words(around));
    let says = |said: &[String], known: &[&str]| said.iter().any(|word| known.contains(&word.as_str()));
    let account = ["account", "compte", "konto", "cuenta", "conta", "subscription", "abonnement"];
    if says(&around, &account) {
        return says(&asks, &account);
    }
    let pays = [
        "pay", "payment", "buy", "purchase", "order", "checkout", "donate", "payer", "paiement",
        "acheter", "achat", "commander", "commande", "régler",
    ];
    is_money(asked) || says(&asks, &pays)
}
