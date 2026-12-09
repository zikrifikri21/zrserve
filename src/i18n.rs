//! Translations for the window and tray. Keys are English; anything not in a table is shown as is.
//! zrserve.exe prints English and its output is translated only for display, because the window
//! reads the original text to determine service states.

use std::sync::atomic::{AtomicU8, Ordering};

pub const LANGUAGES: [(&str, &str); 3] = [("en", "English"), ("id", "Indonesia"), ("ja", "日本語")];

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(code: &str) {
    let index = LANGUAGES.iter().position(|l| l.0 == code).unwrap_or(0);
    CURRENT.store(index as u8, Ordering::Relaxed);
}

pub fn is_japanese() -> bool {
    CURRENT.load(Ordering::Relaxed) == 2
}

pub fn t(english: &str) -> &str {
    let language = CURRENT.load(Ordering::Relaxed);
    if language == 0 {
        return english;
    }
    match TABLE.iter().find(|row| row.0 == english) {
        Some(row) if language == 1 => row.1,
        Some(row) => row.2,
        None => english,
    }
}

/// Match a line against a pattern containing "{}" and return the captured pieces.
fn capture<'a>(pattern: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut literals = pattern.split("{}");
    let mut rest = text.strip_prefix(literals.next()?)?;
    let mut literals = literals.peekable();
    let mut found = Vec::new();
    while let Some(literal) = literals.next() {
        let at = match (literals.peek(), literal.is_empty()) {
            // the pattern ends with "{}"
            (None, true) => rest.len(),
            // the final literal must sit at the end of the line
            (None, false) => rest.strip_suffix(literal)?.len(),
            _ => rest.find(literal)?,
        };
        found.push(&rest[..at]);
        rest = &rest[at + literal.len()..];
    }
    rest.is_empty().then_some(found)
}

fn message(text: &str, language: u8) -> Option<String> {
    LOG.iter().find_map(|(source, indonesian, japanese)| {
        let values = capture(source, text)?;
        let target = if language == 1 { indonesian } else { japanese };
        let mut pieces = target.split("{}");
        let mut out = pieces.next().unwrap_or_default().to_owned();
        for (value, piece) in values.iter().zip(pieces) {
            // a capture can itself be a message, e.g. "FAILED: port 80 did not open (...)"
            out += &message(value, language).unwrap_or_else(|| (*value).to_owned());
            out += piece;
        }
        Some(out)
    })
}

/// One line of zrserve.exe output in the selected language; unknown lines are left alone.
pub fn line(text: &str) -> String {
    let language = CURRENT.load(Ordering::Relaxed);
    if language == 0 {
        return text.to_owned();
    }
    if let Some(out) = message(text, language) {
        return out;
    }
    // the "service-name   message" form
    if let Some((name, rest)) = text.split_once(' ') {
        let trimmed = rest.trim_start();
        if let Some(out) = message(trimmed, language) {
            return format!("{name} {}{out}", &rest[..rest.len() - trimmed.len()]);
        }
    }
    text.to_owned()
}

/// Translate, then fill each "{}" in order.
pub fn tf(english: &str, values: &[&str]) -> String {
    let mut pieces = t(english).split("{}");
    let mut out = pieces.next().unwrap_or_default().to_owned();
    for (i, piece) in pieces.enumerate() {
        out += values.get(i).copied().unwrap_or_default();
        out += piece;
    }
    out
}

// (zrserve.exe output, Indonesian, Japanese). Order matters: more specific patterns come first.
const LOG: &[(&str, &str, &str)] = &[
    ("not installed", "belum dipasang", "未インストール"),
    (
        "not installed; add it on the Versions page",
        "belum dipasang; pasang lewat halaman Versi",
        "未インストールです。「バージョン」画面で追加してください",
    ),
    ("running", "jalan", "稼働中"),
    ("stopped", "mati", "停止中"),
    (
        "process alive, port closed",
        "proses hidup, port tertutup",
        "プロセスは起動中、ポートは閉じています",
    ),
    (
        "port used by another program",
        "port dipakai program lain",
        "他のプログラムがポートを使用中",
    ),
    ("already running", "sudah jalan", "すでに起動しています"),
    ("running on port {}", "jalan di port {}", "ポート {} で起動しました"),
    ("started", "dijalankan", "起動しました"),
    (
        "not started by zrserve",
        "tidak dijalankan zrserve",
        "zrserve が起動したものではありません",
    ),
    (
        "FAILED: port {} is used by another program",
        "GAGAL: port {} dipakai program lain",
        "失敗: ポート {} は他のプログラムが使用中です",
    ),
    ("FAILED: {} (see {})", "GAGAL: {} (lihat {})", "失敗: {}({} を参照)"),
    ("FAILED: {}", "GAGAL: {}", "失敗: {}"),
    (
        "port {} did not open",
        "port {} tidak terbuka",
        "ポート {} が開きません",
    ),
    ("did not stop yet", "belum berhenti", "まだ停止していません"),
    ("error: {}", "error: {}", "エラー: {}"),
    ("warning: {}", "peringatan: {}", "警告: {}"),
    (
        "some services failed",
        "ada layanan yang gagal",
        "一部のサービスが失敗しました",
    ),
    (
        "some services did not stop",
        "ada layanan yang belum berhenti",
        "一部のサービスが停止していません",
    ),
    (
        "note: Windows does not trust the HTTPS certificate yet (Preferences > Trust HTTPS certificate)",
        "catatan: sertifikat HTTPS belum dipercaya Windows (Preferences > Trust HTTPS certificate)",
        "注意: HTTPS 証明書はまだ Windows に信頼されていません(設定 > HTTPS 証明書を信頼)",
    ),
    (
        "note: this source has no checksum; HTTPS only",
        "catatan: sumber ini tidak menyediakan checksum; hanya HTTPS",
        "注意: この配布元はチェックサムを提供していません(HTTPS のみ)",
    ),
    (
        "HTTPS disabled: {}",
        "HTTPS dimatikan: {}",
        "HTTPS を無効にしました: {}",
    ),
    (
        "invalid nginx config:{}",
        "config nginx salah:{}",
        "nginx の設定が不正です:{}",
    ),
    (
        "hosts updated (Administrator)",
        "hosts diperbarui (Administrator)",
        "hosts を更新しました(管理者)",
    ),
    ("hosts updated", "hosts diperbarui", "hosts を更新しました"),
    (
        "hosts NOT updated",
        "hosts TIDAK diperbarui",
        "hosts は更新されていません",
    ),
    (
        "{} (needs Administrator rights)",
        "{} (jalankan terminal sebagai Administrator)",
        "{}(管理者権限が必要です)",
    ),
    ("nginx reloaded", "nginx dimuat ulang", "nginx を再読み込みしました"),
    ("{} sites", "{} situs", "サイト {} 件"),
    (
        "skipped {}: name already used",
        "lewati {}: nama sudah dipakai",
        "{} をスキップ: 名前が使用済みです",
    ),
    ("ports saved", "port disimpan", "ポートを保存しました"),
    (
        "no port changed",
        "tidak ada port yang berubah",
        "変更されたポートはありません",
    ),
    (
        "port {} is used twice: {} and {}",
        "port {} dipakai dua kali: {} dan {}",
        "ポート {} が重複しています: {} と {}",
    ),
    (
        "not a port number: {}",
        "bukan nomor port: {}",
        "ポート番号ではありません: {}",
    ),
    (
        "port {} is out of range",
        "port {} di luar jangkauan",
        "ポート {} が範囲外です",
    ),
    ("finished ({})", "selesai ({})", "完了({})"),
    (
        "folder not found: {}",
        "folder tidak ada: {}",
        "フォルダーがありません: {}",
    ),
    (
        "{} stopped immediately, see the log",
        "{} langsung berhenti, lihat log",
        "{} はすぐに停止しました。ログを確認してください",
    ),
    (
        "data folder not found: {}",
        "data dir tidak ada: {}",
        "データフォルダーがありません: {}",
    ),
    (
        "data folder was made by PostgreSQL {}, which does not match {}",
        "data dir dibuat PostgreSQL {}, tidak cocok dengan {}",
        "データフォルダーは PostgreSQL {} で作成されたもので、{} と一致しません",
    ),
    (
        "creating a new data folder: {}",
        "membuat data dir baru: {}",
        "新しいデータフォルダーを作成: {}",
    ),
    ("downloading {}", "mengunduh {}", "ダウンロード中: {}"),
    ("extracting {}", "mengekstrak {}", "展開中: {}"),
    ("installed: {}", "terpasang: {}", "インストールしました: {}"),
    ("{} matches", "{} cocok", "{} が一致しました"),
    (
        "{} does not match, download discarded",
        "{} tidak cocok, unduhan dibuang",
        "{} が一致しないため、ダウンロードを破棄しました",
    ),
    (
        "download failed: {}",
        "unduhan gagal: {}",
        "ダウンロードに失敗しました: {}",
    ),
    ("already exists: {}", "sudah ada: {}", "すでに存在します: {}"),
    (
        "not installed: {}",
        "belum terpasang: {}",
        "インストールされていません: {}",
    ),
    (
        "rustup is installing {}",
        "rustup memasang {}",
        "rustup が {} をインストールしています",
    ),
    (
        "{} is now the Windows default; open a new terminal. Old PATH: {}",
        "{} jadi bawaan Windows; buka terminal baru. PATH lama: {}",
        "{} を Windows の既定にしました。新しいターミナルを開いてください。以前の PATH: {}",
    ),
    (
        "{} is now the rustup default",
        "{} jadi bawaan rustup",
        "{} を rustup の既定にしました",
    ),
    ("{} is now {}", "{} sekarang {}", "{} は {} になりました"),
    (
        "new root certificate created",
        "sertifikat induk baru dibuat",
        "新しいルート証明書を作成しました",
    ),
    (
        "certificate already trusted",
        "sertifikat sudah dipercaya",
        "証明書はすでに信頼されています",
    ),
    (
        "certificate trusted; close and reopen your browser",
        "sertifikat dipercaya; tutup lalu buka lagi browser",
        "証明書を信頼しました。ブラウザーを開き直してください",
    ),
    (
        "certificate not added (cancelled?)",
        "sertifikat tidak ditambahkan (dibatalkan?)",
        "証明書は追加されませんでした(キャンセル?)",
    ),
    ("certificate removed", "sertifikat dicabut", "証明書を削除しました"),
    (
        "Windows will ask you to confirm; click Yes to trust {}",
        "Windows akan meminta konfirmasi; klik Yes untuk mempercayai {}",
        "Windows が確認を求めます。{} を信頼するには「はい」を押してください",
    ),
];

// (English, Indonesian, Japanese)
const TABLE: &[(&str, &str, &str)] = &[
    ("Project folders", "Folder proyek", "プロジェクトフォルダー"),
    (
        "Every folder inside these becomes a site. The first one is used by Root and Quick App. Your files are not moved.",
        "Setiap folder di dalamnya menjadi satu situs. Folder pertama dipakai oleh Root dan Quick App. File Anda tidak dipindahkan.",
        "この中の各フォルダーがサイトになります。最初のフォルダーは Root と Quick App で使われます。ファイルは移動しません。",
    ),
    ("Change", "Ganti", "変更"),
    ("Make main", "Jadikan utama", "メインにする"),
    ("Add folder", "Tambah folder", "フォルダーを追加"),
    (
        "Choose a project folder",
        "Pilih folder proyek",
        "プロジェクトフォルダーを選択",
    ),
    (
        "That folder is already listed.",
        "Folder itu sudah ada di daftar.",
        "そのフォルダーはすでに登録されています。",
    ),
    // judul dan beranda
    (
        "Local Development Environment",
        "Lingkungan Pengembangan Lokal",
        "ローカル開発環境",
    ),
    ("Welcome to ", "Selamat datang di ", "ようこそ "),
    (
        "Your local development environment. Simple, fast, and ready to build.",
        "Lingkungan pengembangan lokal Anda. Sederhana, cepat, dan siap dipakai.",
        "あなたのローカル開発環境。シンプルで速く、すぐに使えます。",
    ),
    ("Start All", "Mulai Semua", "すべて開始"),
    ("Stop All", "Stop Semua", "すべて停止"),
    ("Web", "Web", "ウェブ"),
    ("Database", "Database", "データベース"),
    ("Terminal", "Terminal", "ターミナル"),
    ("Root", "Root", "ルート"),
    (
        "Choose an action to get started.",
        "Pilih tindakan untuk memulai.",
        "操作を選んでください。",
    ),
    ("Checking services…", "Memeriksa layanan…", "サービスを確認中…"),
    ("Done.", "Selesai.", "完了しました。"),
    ("Working…", "Sedang bekerja…", "処理中…"),
    ("Running: {}…", "Menjalankan: {}…", "実行中: {}…"),
    (
        "Start All starts the services. Web lists your sites. Click the status at the bottom left to control each service.",
        "Mulai Semua menyalakan layanan. Web menampilkan daftar situs. Klik status di kiri bawah untuk mengatur tiap layanan.",
        "「すべて開始」でサービスを起動します。「ウェブ」はサイト一覧です。左下の状態表示をクリックすると各サービスを操作できます。",
    ),
    (
        "Hint: close any other server stack that is using the same port.",
        "Petunjuk: tutup server lain yang memakai port yang sama.",
        "ヒント: 同じポートを使用している他のサーバーを終了してください。",
    ),
    // footer
    ("All services stopped", "Semua layanan mati", "すべて停止中"),
    ("Services running", "Layanan berjalan", "サービス稼働中"),
    (
        "{} of {} services running",
        "{} dari {} layanan berjalan",
        "{} / {} サービスが稼働中",
    ),
    // menu
    ("WORKSPACE", "RUANG KERJA", "ワークスペース"),
    ("SERVICES", "LAYANAN", "サービス"),
    ("Project", "Proyek", "プロジェクト"),
    ("Quick app", "Aplikasi cepat", "クイックアプリ"),
    ("Apps & Cron", "Aplikasi & Cron", "アプリと Cron"),
    ("Versions", "Versi", "バージョン"),
    ("Tools", "Alat", "ツール"),
    ("Preferences", "Pengaturan", "設定"),
    ("Exit", "Keluar", "終了"),
    ("Open zrserve", "Buka zrserve", "zrserve を開く"),
    ("Open Mailpit", "Buka Mailpit", "Mailpit を開く"),
    ("Services page", "Halaman layanan", "サービス画面"),
    // layanan
    ("Services", "Layanan", "サービス"),
    ("Sites", "Situs", "サイト"),
    ("Quick App", "Aplikasi Cepat", "クイックアプリ"),
    ("Start", "Mulai", "開始"),
    ("Restart", "Mulai ulang", "再起動"),
    ("Stop", "Stop", "停止"),
    ("Reload", "Muat ulang", "再読み込み"),
    ("Refresh", "Segarkan", "更新"),
    ("Search sites", "Cari situs", "サイトを検索"),
    // pengaturan
    (
        "Domain pattern, must contain {name}. Example: {name}.test",
        "Pola domain, harus memuat {name}. Contoh: {name}.test",
        "ドメインの形式({name} が必要)。例: {name}.test",
    ),
    ("Apply", "Terapkan", "適用"),
    ("Ports", "Port", "ポート"),
    (
        "Nginx HTTPS (0 = off)",
        "Nginx HTTPS (0 = mati)",
        "Nginx HTTPS (0 = 無効)",
    ),
    ("PHP (first worker)", "PHP (worker pertama)", "PHP(最初のワーカー)"),
    ("Apply ports", "Terapkan port", "ポートを適用"),
    (
        "Running services are restarted. Update DB_PORT in your projects' .env if you change a database port.",
        "Layanan yang berjalan akan dimulai ulang. Ubah juga DB_PORT di .env proyek kalau port database diganti.",
        "稼働中のサービスは再起動されます。データベースのポートを変えた場合は、プロジェクトの .env の DB_PORT も変更してください。",
    ),
    ("Startup and tray", "Startup dan tray", "起動とトレイ"),
    (
        "Run zrserve when Windows starts (hidden in the tray)",
        "Jalankan zrserve saat Windows menyala (tersembunyi di tray)",
        "Windows の起動時に zrserve を実行(トレイに常駐)",
    ),
    (
        "Start all services when zrserve opens",
        "Mulai semua layanan saat zrserve dibuka",
        "zrserve の起動時にすべてのサービスを開始",
    ),
    (
        "Keep the tray icon after closing the window",
        "Pertahankan ikon tray setelah jendela ditutup",
        "ウィンドウを閉じてもトレイアイコンを残す",
    ),
    (
        "Database button opens",
        "Tombol Database membuka",
        "データベースボタンで開くアプリ",
    ),
    (
        "The local certificate is trusted. Site links open with https://.",
        "Sertifikat lokal sudah dipercaya. Tautan situs dibuka dengan https://.",
        "ローカル証明書は信頼されています。サイトは https:// で開きます。",
    ),
    (
        "Trust the local certificate once so browsers accept https://. Windows will ask you to confirm.",
        "Percayai sertifikat lokal sekali supaya browser menerima https://. Windows akan meminta konfirmasi.",
        "ブラウザーが https:// を受け付けるよう、ローカル証明書を一度だけ信頼してください。Windows が確認を求めます。",
    ),
    (
        "Trust HTTPS certificate",
        "Percayai sertifikat HTTPS",
        "HTTPS 証明書を信頼",
    ),
    ("Remove certificate", "Hapus sertifikat", "証明書を削除"),
    ("Edit zrserve.toml", "Ubah zrserve.toml", "zrserve.toml を編集"),
    ("Open logs", "Buka log", "ログを開く"),
    ("Updates", "Pembaruan", "アップデート"),
    ("Setup", "Pengaturan awal", "初期設定"),
    (
        "Choose where your projects live and what to install. You can change all of this later.",
        "Pilih lokasi proyek dan apa yang ingin dipasang. Semua ini bisa diubah nanti.",
        "プロジェクトの場所とインストールする項目を選んでください。後から変更できます。",
    ),
    ("Install selected", "Pasang yang dipilih", "選択をインストール"),
    ("Done", "Selesai", "完了"),
    ("Check for updates", "Cek pembaruan", "更新を確認"),
    ("Update now", "Perbarui sekarang", "今すぐ更新"),
    // versi
    (
        "Official download page",
        "Halaman unduh resmi",
        "公式ダウンロードページ",
    ),
    ("Open folder", "Buka folder", "フォルダーを開く"),
    ("Rescan", "Pindai ulang", "再スキャン"),
    (
        "Show online versions",
        "Lihat versi online",
        "オンラインのバージョンを表示",
    ),
    ("Download", "Unduh", "ダウンロード"),
    ("Installed", "Terpasang", "インストール済み"),
    ("Downloaded zip files", "Berkas zip terunduh", "ダウンロード済みの zip"),
    ("Available online", "Tersedia online", "オンラインで入手可能"),
    ("In use", "Dipakai", "使用中"),
    ("Use", "Pakai", "使う"),
    (
        "Set as Windows default",
        "Jadikan default Windows",
        "Windows の既定にする",
    ),
    ("Extract", "Ekstrak", "展開"),
    ("major, e.g. 17", "mayor, mis. 17", "メジャー番号 例: 17"),
    (
        "stable or e.g. 1.90.0",
        "stable atau mis. 1.90.0",
        "stable または 例: 1.90.0",
    ),
    (
        "exact version, e.g. 8.4.3",
        "versi persis, mis. 8.4.3",
        "正確なバージョン 例: 8.4.3",
    ),
    (
        "Python: download manually, then extract it into this folder.",
        "Python: unduh manual, lalu ekstrak ke folder ini.",
        "Python は手動でダウンロードし、このフォルダーに展開してください。",
    ),
    ("Downloading… {} MB", "Mengunduh… {} MB", "ダウンロード中… {} MB"),
    (
        "Asking the official site…",
        "Menanyakan situs resmi…",
        "公式サイトに問い合わせ中…",
    ),
    (
        "Switch {} to {}? Each series has its own data folder, so databases from another series will not appear. A newer minor version in the same series upgrades the data and may not be reversible. Back up first.",
        "Ganti {} ke {}? Tiap seri punya folder data sendiri, jadi database dari seri lain tidak akan muncul. Versi minor yang lebih baru di seri sama akan meng-upgrade data dan mungkin tidak bisa dikembalikan. Cadangkan dulu.",
        "{} を {} に切り替えますか?系列ごとにデータフォルダーが別なので、他の系列のデータベースは表示されません。同じ系列の新しいマイナー版はデータをアップグレードし、元に戻せない場合があります。先にバックアップしてください。",
    ),
    ("Yes, switch", "Ya, ganti", "切り替える"),
    ("Cancel", "Batal", "キャンセル"),
    // aplikasi dan cron
    ("Applications", "Aplikasi", "アプリケーション"),
    (
        "Auto = started by Start All and stopped by Stop All.",
        "Auto = ikut dijalankan Mulai Semua dan dihentikan Stop Semua.",
        "自動 = 「すべて開始」で起動し、「すべて停止」で停止します。",
    ),
    ("Auto", "Auto", "自動"),
    ("Remove", "Hapus", "削除"),
    ("Add", "Tambah", "追加"),
    ("name", "nama", "名前"),
    ("folder", "folder", "フォルダー"),
    ("command", "perintah", "コマンド"),
    ("Cron jobs", "Job cron", "Cron ジョブ"),
    (
        "Jobs run only while zrserve is open (the tray counts). Schedule: minute hour day month weekday.",
        "Job hanya jalan selama zrserve terbuka (di tray juga dihitung). Jadwal: menit jam tanggal bulan hari.",
        "ジョブは zrserve の起動中(トレイ常駐を含む)のみ実行されます。書式: 分 時 日 月 曜日。",
    ),
    ("invalid schedule", "jadwal tidak sah", "スケジュールが不正です"),
    ("Run now", "Jalankan sekarang", "今すぐ実行"),
    // quick app
    ("New project in {}", "Proyek baru di {}", "{} に新規プロジェクト"),
    ("project-name", "nama-proyek", "プロジェクト名"),
    (
        "Also create a MySQL database with the same name",
        "Buat juga database MySQL dengan nama yang sama",
        "同じ名前の MySQL データベースも作成",
    ),
    (
        "Built-in templates. Add your own in usr\\sites.conf.",
        "Template bawaan. Tambahkan milik Anda di usr\\sites.conf.",
        "組み込みテンプレートです。独自のものは usr\\sites.conf に追加できます。",
    ),
    (
        "Creating {} with {}. Follow the progress in the console window.",
        "Membuat {} dengan {}. Pantau prosesnya di jendela konsol.",
        "{} を {} で作成中です。進行状況はコンソールで確認してください。",
    ),
    // pesan kesalahan
    (
        "The pattern must contain {name}, for example {name}.test",
        "Pola harus memuat {name}, contoh: {name}.test",
        "形式には {name} が必要です。例: {name}.test",
    ),
    (
        "Names may only use letters, numbers, - and _",
        "Nama hanya boleh huruf, angka, - dan _",
        "名前に使えるのは英数字、-、_ だけです",
    ),
    ("Already exists: {}", "Sudah ada: {}", "すでに存在します: {}"),
    ("Not found: {}", "Tidak ditemukan: {}", "見つかりません: {}"),
    (
        "Terminal button opens",
        "Tombol Terminal membuka",
        "ターミナルボタンで開くもの",
    ),
    ("Or any other program", "Atau program lain", "その他のプログラム"),
    (
        "Could not change the startup setting",
        "Gagal mengubah pengaturan startup",
        "スタートアップ設定を変更できませんでした",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_complete_and_keeps_placeholders() {
        for (en, id, ja) in TABLE {
            for text in [id, ja] {
                assert!(!text.is_empty(), "{en}");
                assert_eq!(en.matches("{}").count(), text.matches("{}").count(), "{en}");
                assert_eq!(en.contains("{name}"), text.contains("{name}"), "{en}");
            }
        }
    }

    #[test]
    fn command_output_is_translated_for_display() {
        // the only test touching the global language, so tests can run in parallel
        assert_eq!(tf("{} of {} services running", &["1", "3"]), "1 of 3 services running");
        set("id");
        assert_eq!(line("nginx        running on port 80"), "nginx        jalan di port 80");
        assert_eq!(
            line("mysql        FAILED: port 3306 did not open (see a/b.log)"),
            "mysql        GAGAL: port 3306 tidak terbuka (lihat a/b.log)"
        );
        assert_eq!(line("error: some services failed"), "error: ada layanan yang gagal");
        assert_eq!(line("3 sites"), "3 situs");
        assert_eq!(line("unknown line"), "unknown line");
        set("en");
        assert_eq!(
            line("nginx        running on port 80"),
            "nginx        running on port 80"
        );
        for (source, indonesian, japanese) in LOG {
            for target in [indonesian, japanese] {
                assert_eq!(source.matches("{}").count(), target.matches("{}").count(), "{source}");
            }
        }
    }
}
