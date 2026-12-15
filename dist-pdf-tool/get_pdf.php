<?php
// Serve a stored PDF. Open the tool as index.html?load_url=get_pdf.php%3Fid%3D123&save_url=save_pdf.php%3Fid%3D123
// Login and per-document rights: see pdf_config.php ('auth'). The reply carries an ETag that
// the editor sends back on save (If-Match), so two people editing one file can't overwrite each other.
require __DIR__ . '/pdf_common.php';
$id = pdf_id();
pdf_authorize('read', $id);
$path = pdf_path($id);
if (!is_file($path)) { pdf_fail(404, 'not found'); }
$v = pdf_version($path);
header('Content-Type: application/pdf');
header('Content-Length: ' . filesize($path));
header('ETag: "' . $v . '"');
header('Cache-Control: private, no-store');
header('X-Content-Type-Options: nosniff');
readfile($path);
