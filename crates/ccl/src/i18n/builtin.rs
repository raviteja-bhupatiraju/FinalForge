//! CCL's own strings in the languages it ships (English, German, French,
//! Spanish): dialog buttons, the data navigator's hints, the standard
//! actions' captions, the print dialogs and the preview, the calendar.
//! Compiled only with feature `i18n`; [`crate::bstr!`] looks them up.
//!
//! A program adds languages (or overrides these) with
//! [`add_builtin_translations`](super::add_builtin_translations) or any
//! catalog: the English text is the message id.

/// (English, German, French, Spanish).
pub(super) const STRINGS: &[(&str, &str, &str, &str)] = &[
    // Dialog buttons.
    ("OK", "OK", "OK", "Aceptar"),
    ("Cancel", "Abbrechen", "Annuler", "Cancelar"),
    ("&Yes", "&Ja", "&Oui", "&Sí"),
    ("&No", "&Nein", "&Non", "&No"),
    ("&Abort", "&Abbrechen", "&Abandonner", "&Anular"),
    ("&Retry", "&Wiederholen", "&Réessayer", "&Reintentar"),
    ("&Ignore", "&Ignorieren", "&Ignorer", "&Omitir"),
    ("&All", "&Alle", "&Tous", "&Todos"),
    (
        "N&o to All",
        "N&ein für alle",
        "N&on pour tous",
        "N&o a todo",
    ),
    (
        "Yes to &All",
        "Ja für &alle",
        "Oui pour &tous",
        "Sí a &todo",
    ),
    ("&Close", "&Schließen", "&Fermer", "&Cerrar"),
    ("&Help", "&Hilfe", "&Aide", "&Ayuda"),
    ("&Apply", "&Übernehmen", "&Appliquer", "&Aplicar"),
    // The folder chooser.
    (
        "Select a folder",
        "Ordner auswählen",
        "Choisir un dossier",
        "Seleccionar una carpeta",
    ),
    (
        "Select folder",
        "Ordner auswählen",
        "Choisir un dossier",
        "Seleccionar carpeta",
    ),
    ("Path:", "Pfad:", "Chemin :", "Ruta:"),
    ("Favorites", "Favoriten", "Favoris", "Favoritos"),
    ("Recent", "Zuletzt verwendet", "Récents", "Recientes"),
    ("Folders", "Ordner", "Dossiers", "Carpetas"),
    (
        "no folders",
        "keine Ordner",
        "aucun dossier",
        "sin carpetas",
    ),
    (
        "No folders here",
        "Keine Ordner hier",
        "Aucun dossier ici",
        "No hay carpetas aquí",
    ),
    ("Choose", "Auswählen", "Choisir", "Elegir"),
    ("Pin", "Anheften", "Épingler", "Anclar"),
    ("Unpin", "Lösen", "Détacher", "Desanclar"),
    ("Pinned", "Angeheftet:", "Épinglé :", "Anclada:"),
    ("Unpinned", "Gelöst:", "Détaché :", "Desanclada:"),
    (
        "Already a favorite",
        "Bereits ein Favorit",
        "Déjà un favori",
        "Ya es un favorito",
    ),
    (
        "Type or paste a folder path",
        "Ordnerpfad eingeben oder einfügen",
        "Saisissez ou collez un chemin de dossier",
        "Escriba o pegue la ruta de una carpeta",
    ),
    (
        "Enter chooses this folder",
        "Eingabe wählt diesen Ordner",
        "Entrée choisit ce dossier",
        "Intro elige esta carpeta",
    ),
    (
        "That folder does not exist",
        "Dieser Ordner existiert nicht",
        "Ce dossier n'existe pas",
        "Esa carpeta no existe",
    ),
    (
        "That is a file, not a folder",
        "Das ist eine Datei, kein Ordner",
        "C'est un fichier, pas un dossier",
        "Es un archivo, no una carpeta",
    ),
    (
        "That folder is not there any more",
        "Dieser Ordner ist nicht mehr vorhanden",
        "Ce dossier n'existe plus",
        "Esa carpeta ya no existe",
    ),
    (
        "Enter choose  Tab complete  Alt+Up parent  Ctrl+D pin  Esc cancel",
        "Eingabe wählen  Tab ergänzen  Alt+Auf übergeordnet  Strg+D anheften  Esc abbrechen",
        "Entrée choisir  Tab compléter  Alt+Haut parent  Ctrl+D épingler  Échap annuler",
        "Intro elegir  Tab completar  Alt+Arriba superior  Ctrl+D anclar  Esc cancelar",
    ),
    (
        "Enter go  Ctrl+D pin/unpin  Ctrl+L path  Esc cancel",
        "Eingabe öffnen  Strg+D anheften/lösen  Strg+L Pfad  Esc abbrechen",
        "Entrée ouvrir  Ctrl+D épingler/détacher  Ctrl+L chemin  Échap annuler",
        "Intro abrir  Ctrl+D anclar/desanclar  Ctrl+L ruta  Esc cancelar",
    ),
    (
        "Enter choose  Ctrl+D pin  Ctrl+L path  Esc cancel",
        "Eingabe wählen  Strg+D anheften  Strg+L Pfad  Esc abbrechen",
        "Entrée choisir  Ctrl+D épingler  Ctrl+L chemin  Échap annuler",
        "Intro elegir  Ctrl+D anclar  Ctrl+L ruta  Esc cancelar",
    ),
    // Message dialog captions.
    ("Warning", "Warnung", "Avertissement", "Advertencia"),
    ("Error", "Fehler", "Erreur", "Error"),
    ("Information", "Information", "Information", "Información"),
    ("Confirm", "Bestätigen", "Confirmation", "Confirmar"),
    // Data navigator hints.
    (
        "First record",
        "Erster Datensatz",
        "Premier enregistrement",
        "Primer registro",
    ),
    (
        "Prior record",
        "Vorheriger Datensatz",
        "Enregistrement précédent",
        "Registro anterior",
    ),
    (
        "Next record",
        "Nächster Datensatz",
        "Enregistrement suivant",
        "Registro siguiente",
    ),
    (
        "Last record",
        "Letzter Datensatz",
        "Dernier enregistrement",
        "Último registro",
    ),
    (
        "Insert record",
        "Datensatz einfügen",
        "Insérer un enregistrement",
        "Insertar registro",
    ),
    (
        "Delete record",
        "Datensatz löschen",
        "Supprimer l'enregistrement",
        "Eliminar registro",
    ),
    (
        "Edit record",
        "Datensatz bearbeiten",
        "Modifier l'enregistrement",
        "Editar registro",
    ),
    (
        "Post edit",
        "Änderungen speichern",
        "Valider les modifications",
        "Guardar cambios",
    ),
    (
        "Cancel edit",
        "Änderungen verwerfen",
        "Annuler les modifications",
        "Cancelar cambios",
    ),
    (
        "Refresh data",
        "Daten aktualisieren",
        "Actualiser les données",
        "Actualizar datos",
    ),
    // Standard actions.
    ("Cu&t", "&Ausschneiden", "Co&uper", "Cor&tar"),
    ("&Copy", "&Kopieren", "&Copier", "&Copiar"),
    ("&Paste", "E&infügen", "C&oller", "&Pegar"),
    (
        "Select &All",
        "&Alles auswählen",
        "&Tout sélectionner",
        "Seleccionar &todo",
    ),
    ("&Undo", "&Rückgängig", "&Annuler", "&Deshacer"),
    ("&Redo", "&Wiederherstellen", "&Rétablir", "&Rehacer"),
    ("&Delete", "&Löschen", "&Supprimer", "&Eliminar"),
    ("&Open...", "Ö&ffnen...", "&Ouvrir...", "&Abrir..."),
    (
        "Save &As...",
        "Speichern &unter...",
        "Enregistrer &sous...",
        "Guardar &como...",
    ),
    ("E&xit", "&Beenden", "&Quitter", "&Salir"),
    ("&Find...", "&Suchen...", "&Rechercher...", "&Buscar..."),
    (
        "Find &Next",
        "&Weitersuchen",
        "Rechercher le &suivant",
        "Buscar &siguiente",
    ),
    (
        "&Replace...",
        "&Ersetzen...",
        "R&emplacer...",
        "&Reemplazar...",
    ),
    ("C&lose", "S&chließen", "&Fermer", "&Cerrar"),
    ("&Cascade", "Ü&berlappend", "&Cascade", "&Cascada"),
    (
        "Tile &Horizontally",
        "&Horizontal anordnen",
        "Mosaïque &horizontale",
        "Mosaico &horizontal",
    ),
    (
        "&Tile Vertically",
        "&Vertikal anordnen",
        "Mosaïque &verticale",
        "Mosaico &vertical",
    ),
    ("&Arrange", "&Anordnen", "&Réorganiser", "&Organizar"),
    (
        "&Minimize All",
        "Alle &minimieren",
        "&Tout réduire",
        "&Minimizar todo",
    ),
    (
        "Select &Color...",
        "&Farbe auswählen...",
        "Choisir la &couleur...",
        "Seleccionar &color...",
    ),
    (
        "&Copy Selection",
        "Auswahl &kopieren",
        "&Copier la sélection",
        "&Copiar selección",
    ),
    (
        "&Delete Selection",
        "Auswahl &löschen",
        "&Supprimer la sélection",
        "&Eliminar selección",
    ),
    ("&Previous", "&Zurück", "&Précédent", "&Anterior"),
    ("&Next", "&Weiter", "&Suivant", "&Siguiente"),
    // Printing.
    ("Print", "Drucken", "Imprimer", "Imprimir"),
    (
        "Print Setup",
        "Druckereinrichtung",
        "Configuration de l'impression",
        "Configurar impresión",
    ),
    (
        "Page Setup",
        "Seite einrichten",
        "Mise en page",
        "Configurar página",
    ),
    (
        "Print Preview",
        "Druckvorschau",
        "Aperçu avant impression",
        "Vista previa de impresión",
    ),
    ("&Print...", "&Drucken...", "&Imprimer...", "&Imprimir..."),
    (
        "Save as P&DF...",
        "Als P&DF speichern...",
        "Enregistrer en P&DF...",
        "Guardar como P&DF...",
    ),
    ("Page", "Seite", "Page", "Página"),
    ("of", "von", "sur", "de"),
    // The calendar.
    ("Today", "Heute", "Aujourd'hui", "Hoy"),
];

/// The column of `language` in [`STRINGS`] (0: English).
pub(super) fn column(language: &str) -> Option<usize> {
    match language {
        "en" => Some(0),
        "de" => Some(1),
        "fr" => Some(2),
        "es" => Some(3),
        _ => None,
    }
}

/// `english` in column `col`.
pub(super) fn lookup(english: &str, col: usize) -> Option<&'static str> {
    STRINGS.iter().find(|r| r.0 == english).map(|r| match col {
        1 => r.1,
        2 => r.2,
        3 => r.3,
        _ => r.0,
    })
}

/// The English text of a built-in string in any shipped language.
pub(super) fn english_of(text: &str) -> Option<&'static str> {
    STRINGS
        .iter()
        .find(|r| r.0 == text || r.1 == text || r.2 == text || r.3 == text)
        .map(|r| r.0)
}
