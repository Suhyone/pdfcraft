<?php
// Shared by get_pdf.php and save_pdf.php: settings, login check, id check, short error replies.
$PDF_CFG = require __DIR__ . '/pdf_config.php';

function pdf_fail(int $code, string $msg): void {
    http_response_code($code);
    header('Content-Type: text/plain; charset=utf-8');
    exit($msg);
}

// ASCII only: the name goes into a file name, and Windows PHP can't create non-ASCII ones.
function pdf_user_name(): string {
    global $PDF_CFG;
    $n = (string)($_SESSION[$PDF_CFG['session_user_key']] ?? '');
    $n = preg_replace('/[^A-Za-z0-9_-]/', '_', $n);
    return $n === '' ? 'anon' : substr($n, 0, 40);
}

// $action is 'read' or 'write'. Ends the request with 401/403 when not allowed.
function pdf_authorize(string $action, string $id): void {
    global $PDF_CFG;
    if (session_status() === PHP_SESSION_NONE) { session_start(['read_and_close' => false]); }
    switch ($PDF_CFG['auth']) {
        case 'open':
            return;
        case 'callback':
            require_once __DIR__ . '/pdf_auth.php';
            $r = function_exists('pdf_tool_authorize') ? pdf_tool_authorize($action, $id) : false;
            if ($r !== true) { pdf_fail(403, is_string($r) && $r !== '' ? $r : 'forbidden'); }
            return;
        default: // 'session'
            if (empty($_SESSION[$PDF_CFG['session_user_key']])) { pdf_fail(401, 'login required'); }
    }
}

function pdf_id(): string {
    $id = $_GET['id'] ?? '';
    if (!is_string($id) || !preg_match('/^[A-Za-z0-9_-]{1,64}$/', $id)) { pdf_fail(400, 'invalid id'); }
    return $id;
}

function pdf_path(string $id): string {
    global $PDF_CFG;
    return rtrim($PDF_CFG['store_dir'], '/\\') . '/' . $id . '.pdf';
}

// The version of the stored file the editor sends back as If-Match: a hash of its bytes.
function pdf_version(string $path): string {
    return is_file($path) ? sha1_file($path) : '';
}

// Flush a file's (or folder's) bytes to the disk. Best effort: false where the platform can't.
function pdf_fsync(string $path): bool {
    if (!function_exists('fsync')) { return false; }
    $h = @fopen($path, is_dir($path) ? 'r' : 'r+b');
    if (!$h) { return false; }
    $ok = @fsync($h);
    fclose($h);
    return $ok;
}
