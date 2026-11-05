package com.novatool.mashflow;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;

import java.io.File;
import java.io.FileNotFoundException;

/**
 * Fournisseur de contenu minimal pour partager l'APK téléchargé avec
 * l'installeur système.
 *
 * Pourquoi ne pas utiliser {@code androidx.core.content.FileProvider} : la
 * compilation se fait sans Gradle ni dépendance AAR (aapt2 + javac + d8 avec
 * {@code android.jar} seul). Or depuis Android 7 une {@code file://} Uri passée
 * à une autre app lève {@code FileUriExposedException} ; il faut donc une
 * authority {@code content://}. Ce provider fait exactement le travail utile de
 * FileProvider : résoudre un nom de fichier DANS son dossier, en lecture seule,
 * sans jamais sortir de {@code cacheDir/updates}.
 */
public class ApkProvider extends ContentProvider {

    /** MIME attendu par l'installeur de paquets. */
    static final String MIME = "application/vnd.android.package-archive";

    /** Authority déclarée dans AndroidManifest.xml. */
    static final String AUTHORITY = "com.novatool.mashflow.apk";

    /** Uri content:// pour un APK déjà téléchargé dans cacheDir/updates. */
    static Uri uriFor(File apk) {
        return Uri.parse("content://" + AUTHORITY + "/" + Uri.encode(apk.getName()));
    }

    private static File updatesDir(Context context) {
        return new File(context.getCacheDir(), MainActivity.UPDATE_DIR);
    }

    /** Résout un nom d'Uri vers un fichier du dossier, ou null (anti-traversée). */
    private static File resolve(Context context, Uri uri) {
        if (uri == null) return null;
        String name = uri.getLastPathSegment();
        if (name == null || name.isEmpty()) return null;
        if (name.contains("/") || name.contains("\\") || name.contains("..") || name.startsWith(".")) return null;
        File dir = updatesDir(context);
        File file = new File(dir, name);
        try {
            String base = dir.getCanonicalPath() + File.separator;
            if (!file.getCanonicalPath().startsWith(base)) return null;
        } catch (Exception error) {
            return null;
        }
        return file;
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public String getType(Uri uri) {
        return MIME;
    }

    /** L'installeur interroge DISPLAY_NAME / SIZE avant d'ouvrir le flux. */
    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] selectionArgs, String sortOrder) {
        File file = resolve(getContext(), uri);
        if (file == null || !file.exists()) return null;
        String[] columns = projection != null ? projection : new String[] { OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE };
        MatrixCursor cursor = new MatrixCursor(columns, 1);
        Object[] row = new Object[columns.length];
        for (int i = 0; i < columns.length; i++) {
            if (OpenableColumns.DISPLAY_NAME.equals(columns[i])) row[i] = file.getName();
            else if (OpenableColumns.SIZE.equals(columns[i])) row[i] = file.length();
            else row[i] = null;
        }
        cursor.addRow(row);
        return cursor;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (mode != null && mode.contains("w")) throw new FileNotFoundException("lecture seule");
        File file = resolve(getContext(), uri);
        if (file == null || !file.exists()) throw new FileNotFoundException(String.valueOf(uri));
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        throw new UnsupportedOperationException("lecture seule");
    }

    @Override
    public int delete(Uri uri, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("lecture seule");
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("lecture seule");
    }
}
