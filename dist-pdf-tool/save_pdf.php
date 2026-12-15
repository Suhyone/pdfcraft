<?php
// Receive the edited PDF (multipart fields: file, name, save_as) for ?id=<id>.
// Needs a login (pdf_config.php), an If-Match matching the stored file, keeps the previous file in
// versions/, and answers {"version": "<new>"} so the editor can keep saving.
require __DIR__ . '/pdf_common.php';
if ($_SERVER['REQUEST_METHOD'] !== 'POST') { pdf_fail(405, 'POST only'); }
$id = pdf_id();
pdf_authorize('write', $id);

if (!isset($_FILES['file'])) {
    // PHP drops the whole body when it is over post_max_size.
    pdf_fail(413, 'file too large (limit ' . $PDF_CFG['max_mb'] . ' MB)');
}
$err = $_FILES['file']['error'];
if ($err === UPLOAD_ERR_INI_SIZE || $err === UPLOAD_ERR_FORM_SIZE) { pdf_fail(413, 'file too large (limit ' . ini_get('upload_max_filesize') . ')'); }
if ($err !== UPLOAD_ERR_OK) { pdf_fail(400, 'upload failed'); }
$tmp = $_FILES['file']['tmp_name'];
$size = filesize($tmp);
if ($size === false || $size < 20 || $size > $PDF_CFG['max_mb'] * 1048576) { pdf_fail(413, 'file too large (limit ' . $PDF_CFG['max_mb'] . ' MB)'); }

// A PDF starts with %PDF- and ends with %%EOF, and holds no PHP open tag anywhere.
$fh = fopen($tmp, 'rb');
if (!$fh) { pdf_fail(500, 'save failed'); }
$head = fread($fh, 5);
fseek($fh, max(0, $size - 2048));
$tail = fread($fh, 2048);
if ($head !== '%PDF-' || strpos($tail, '%%EOF') === false) { fclose($fh); pdf_fail(415, 'not a pdf'); }
rewind($fh);
$carry = '';
while (!feof($fh)) {
    $chunk = fread($fh, 1048576);
    if ($chunk === false) { break; }
    if (stripos($carry . $chunk, '<?php') !== false) { fclose($fh); pdf_fail(415, 'not a pdf'); }
    $carry = substr($chunk, -5);
}
fclose($fh);

$dir = rtrim($PDF_CFG['store_dir'], '/\\');
$vdir = "$dir/versions";
if (!is_dir($vdir) && !mkdir($vdir, 0750, true) && !is_dir($vdir)) { pdf_fail(500, 'save failed'); }
$ht = "$dir/.htaccess";
if (!is_file($ht)) {
    file_put_contents($ht, "<IfModule mod_authz_core.c>\n  Require all denied\n</IfModule>\n<IfModule !mod_authz_core.c>\n  Order deny,allow\n  Deny from all\n</IfModule>\n");
}

$path = pdf_path($id);
// Leftovers of a save that was cut off (power loss, killed process): never the real file, safe to drop.
foreach (glob("$dir/.$id.*.tmp") ?: [] as $stale) { if (filemtime($stale) < time() - 3600) { @unlink($stale); } }
// One writer at a time per file: compare, keep the old file, swap.
$lock = fopen("$dir/.$id.lock", 'c');
if (!$lock || !flock($lock, LOCK_EX)) { pdf_fail(500, 'save failed'); }
$current = pdf_version($path);
$given = trim($_SERVER['HTTP_IF_MATCH'] ?? '', " \t\"");
$given = preg_replace('/^W\//', '', $given);
if ($current !== '') {
    if ($given === '' && $PDF_CFG['require_if_match']) { flock($lock, LOCK_UN); pdf_fail(428, 'reload the document before saving'); }
    if ($given !== '' && !hash_equals($current, $given)) {
        flock($lock, LOCK_UN);
        pdf_fail(412, 'someone else saved this file after you opened it; save as a copy and reopen');
    }
    $stamp = date('Ymd_His');
    $keep = "$vdir/{$id}_{$stamp}_" . pdf_user_name() . '.pdf';
    $n = 1;
    while (is_file($keep)) { $keep = "$vdir/{$id}_{$stamp}_" . pdf_user_name() . '_' . (++$n) . '.pdf'; }
    if (!copy($path, $keep)) { flock($lock, LOCK_UN); pdf_fail(500, 'save failed'); }
    pdf_fsync($keep);
    $old = glob("$vdir/{$id}_*.pdf") ?: [];
    sort($old);
    foreach (array_slice($old, 0, max(0, count($old) - (int)$PDF_CFG['keep_versions'])) as $f) { @unlink($f); }
}
$stage = "$dir/.$id." . bin2hex(random_bytes(6)) . '.tmp';
if (!move_uploaded_file($tmp, $stage) && !rename($tmp, $stage)) { flock($lock, LOCK_UN); pdf_fail(500, 'save failed'); }
// Power loss: flush the new file's bytes to disk BEFORE it replaces the old one, so a cut leaves
// the old file or the whole new one, never an empty or half-written file under the real name.
pdf_fsync($stage);
if (!rename($stage, $path)) { @unlink($stage); flock($lock, LOCK_UN); pdf_fail(500, 'save failed'); }
pdf_fsync($dir); // the rename itself (a no-op where a folder can't be opened, as on Windows)
$new = pdf_version($path);
flock($lock, LOCK_UN);
header('Content-Type: application/json; charset=utf-8');
echo json_encode(['version' => $new]);
