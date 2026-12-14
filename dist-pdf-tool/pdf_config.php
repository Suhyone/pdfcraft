<?php
// Settings shared by get_pdf.php and save_pdf.php. Edit this file, not the two scripts.
return [
    // Who may open and save.
    //   'session' (default): the request must carry your main site's login session, i.e. the
    //                        PHP session below holds a non-empty $_SESSION[session_user_key].
    //   'callback'         : call pdf_tool_authorize($action, $id) from pdf_auth.php (create it; it must
    //                        return true to allow, or a string / false to refuse). Use it to check
    //                        per-document rights. $action is 'read' or 'write'.
    //   'open'             : no check. Only for a private test server; never in production.
    'auth' => 'session',
    'session_user_key' => 'user_id',
    // Where files live. Keep it outside the web root if you can.
    'store_dir' => __DIR__ . '/../pdf_store',
    // Largest PDF accepted, in MB. Keep upload_max_filesize / post_max_size (.user.ini, .htaccess) above it.
    'max_mb' => 64,
    // Keep the previous file as versions/<id>_<time>_<user id>.pdf on every save, newest N per id.
    'keep_versions' => 50,
    // Refuse a save that carries no If-Match (the editor always sends one it got from get_pdf.php).
    'require_if_match' => true,
];
