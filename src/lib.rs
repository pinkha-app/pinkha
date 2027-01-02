// Clippy juge le code que GÉNÈRE UniFFI, pas seulement le nôtre :
// `uniffi::include_scaffolding!` en bas de ce fichier aspire
// `pinkha.uniffi.rs` dans notre crate. Toute règle qui s'y déclenche fait
// échouer `-D warnings` sur du code que nous n'écrivons pas et ne pouvons pas
// corriger.
//
// `large_const_arrays` s'est mise à mordre avec Rust 1.98 sur le runner CI —
// la machine de dev est en 1.96, d'où un lint vert en local et rouge en CI.
// Le tampon de métadonnées incriminé grandit avec le `.udl`, donc le
// problème ne fera que revenir.
//
// Porté au niveau du crate faute de mieux : on ne peut pas annoter une ligne
// d'un fichier généré. La portée reste étroite (une seule règle) et le code
// que nous écrivons, lui, ne définit aucun grand tableau constant.
#![allow(clippy::large_const_arrays)]

pub mod application;
pub mod domain;
pub mod extractors;
pub mod ffi;
pub mod infrastructure;

pub use ffi::{
    AppAttestProvider, AssetArrivalsFfi, AssetCatchUpFfi, AssetFetchFfi, AssetShareFfi,
    AttestError, BlockKindFfi, BlockPlaceFfi, BlockSearchHitFfi, BlockSelectionActionFfi,
    BlockSelectionOutcomeFfi, BookCrossingFfi, BookCrossingsFfi, BookLinkEffectFfi, BookMetaFfi,
    BookNeighboursFfi, BookSortKeyFfi, BulkOutcomeFfi, CleanImage, ColumnAlignmentFfi,
    ColumnSummaryFfi, CopiedBlocksFfi, DemoLibraryFfi, DiagramDrawer, DiagramPictureFfi,
    DuplicateGroupFfi, DuplicateMemberFfi, DuplicateReportFfi, ImageCleanError, ImportResultFfi,
    KeychainError, LeafBindingPreviewFfi, LeafBookContextFfi, LeafLinkFfi, LeafMetaFfi,
    LeafPageStopFfi, LeafPropertiesFfi, LeafPropertyFfi, LeafRowFfi, LeftBehindCellFfi,
    LibraryCensusFfi, LibraryOrderItemFfi, LibrarySnapshotFfi, LinkedBooksFfi, MigrationAssetsFfi,
    MigrationCategoryFfi, MigrationCountsFfi, MigrationDestinationFfi, MigrationMismatchFfi,
    MigrationNormalisationFfi, MigrationProgressListener, MigrationReportFfi, MigrationSkippedFfi,
    MigrationSourcesFfi, MigrationStepFfi, MirrorFfi, NotionColorsFfi, NotionDatabaseSummaryFfi,
    NotionPageSummaryFfi, OptionCountFfi, PagePreviewFfi, PinkhaApi, PinkhaError, PreviewAssetFfi,
    PublicationFfi, PublishError, PublishErrorCode, PublishImageCleaner, PublishKeychain,
    PublishOutcomeFfi, Publisher, ReadingPlaceFfi, RecentCardFfi, RecentChangeFfi, RecentGroupFfi,
    RecentOrderFfi, RecentPageFfi, RecentReadingFfi, RecentsExpiryFfi, RecentsFfi,
    RecentsRelocationFfi, RecentsRemovalFfi, RepublishReportFfi, ResolvedPlaceFfi,
    RestoreOutcomeFfi, ShelfMetaFfi, ShownInLeafFfi, StoredPublication, SuperSearchResultsFfi,
    TableEditFfi, TagFfi, TagRangeFfi, VaultDownload, VaultEntryKind, VaultFiles, VaultIoError,
    VaultLaunchAssessmentFfi, VaultLaunchRecordFfi, VaultLaunchVerdictFfi, VaultRead,
    VaultRestoreOutcomeFfi, VaultSnapshotCensusFfi, VaultStat, VaultWalkEntry, asset_device_name,
    callout_shown_as, content_markdown, edit_table, evaluate_vault_launch, formula_from_typed,
    formula_is_readable, fresh_pdf_name, fresh_video_name, leaf_link, link_to_heading, pdf_title,
    spoken_formula, table_from_header, tags_in_text, video_title,
};

uniffi::include_scaffolding!("pinkha");
