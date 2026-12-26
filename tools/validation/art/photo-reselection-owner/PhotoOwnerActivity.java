package dev.lutinrs.photo.fixture;

import android.app.Activity;
import android.content.ContentResolver;
import android.content.ContentUris;
import android.content.ContentValues;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.net.Uri;
import android.os.Bundle;
import android.provider.MediaStore;
import java.io.IOException;
import java.io.OutputStream;

/** Disposable API 35 test data. Production apps never depend on this component. */
public final class PhotoOwnerActivity extends Activity {
    private static final String CLIENT = "dev.lutinrs.runnable";
    private static final String SEED = "dev.lutinrs.photo.fixture.SEED";
    private static final String CLEAN = "dev.lutinrs.photo.fixture.CLEAN";
    private static final String FAVORITE_A = "dev.lutinrs.photo.fixture.FAVORITE_A";
    private static final Uri IMAGES = MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);
    private static final String PATH = "Pictures/LutinRS-Rebind-CI/";
    private static final String[] LABELS = {"LutinRS-Rebind-A.png", "LutinRS-Rebind-B.png"};
    private static final int[] COLORS = {0xffb92332, 0xff2478cb};
    private static final Object LEDGER_LOCK = new Object();

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        String action = getIntent().getAction();
        if (!CLIENT.equals(getCallingPackage()) || !(SEED.equals(action) || CLEAN.equals(action) || FAVORITE_A.equals(action))) {
            setResult(RESULT_CANCELED);
            finish();
            return;
        }
        final boolean seed = SEED.equals(action);
        final boolean favoriteA = FAVORITE_A.equals(action);
        new Thread(new Runnable() {
            @Override public void run() {
                Intent result = null;
                try {
                    synchronized (LEDGER_LOCK) {
                        SharedPreferences ledger = getSharedPreferences("owned_fixture_rows", MODE_PRIVATE);
                        ContentResolver resolver = getContentResolver();
                        if (favoriteA) {
                            favoriteOwnedA(resolver, ledger);
                            result = new Intent();
                        } else {
                            clearOwned(resolver, ledger);
                            result = seed ? insertPair(resolver, ledger) : new Intent();
                        }
                    }
                } catch (IOException | RuntimeException failure) {
                    android.util.Log.e("LutinRSPhotoOwner", "could not prepare or clear fixed images", failure);
                }
                final Intent reply = result;
                runOnUiThread(new Runnable() {
                    @Override public void run() {
                        setResult(reply == null ? RESULT_CANCELED : RESULT_OK, reply);
                        finish();
                    }
                });
            }
        }, "lutinrs-photo-owner").start();
    }

    private static void favoriteOwnedA(ContentResolver resolver, SharedPreferences ledger) throws IOException {
        long id = ledger.getLong(LABELS[0], -1);
        if (id <= 0) throw new IOException("synthetic fixture A is not recorded");
        Uri row = ContentUris.withAppendedId(IMAGES, id);
        String filter = MediaStore.MediaColumns.DISPLAY_NAME + "=? AND "
                + MediaStore.MediaColumns.RELATIVE_PATH + "=? AND "
                + MediaStore.MediaColumns.OWNER_PACKAGE_NAME + "=? AND "
                + MediaStore.MediaColumns.IS_FAVORITE + "=0";
        String[] identity = {LABELS[0], PATH, "dev.lutinrs.photo.fixture"};
        ContentValues changes = new ContentValues();
        changes.put(MediaStore.MediaColumns.IS_FAVORITE, 1);
        if (resolver.update(row, changes, filter, identity) != 1)
            throw new IOException("expected exactly one owned fixture A update");
    }

    private static void clearOwned(ContentResolver resolver, SharedPreferences ledger) throws IOException {
        for (String label : LABELS) {
            long id = ledger.getLong(label, -1);
            if (id < 0) continue;
            // Verify our exact fixture metadata before deletion, even if an ID was reused.
            Uri row = ContentUris.withAppendedId(IMAGES, id);
            String match = MediaStore.Images.Media.DISPLAY_NAME + "=? AND "
                    + MediaStore.Images.Media.RELATIVE_PATH + "=? AND "
                    + MediaStore.Images.Media.OWNER_PACKAGE_NAME + "=?";
            String[] identity = {label, PATH, "dev.lutinrs.photo.fixture"};
            resolver.delete(row, match, identity);
            try (android.database.Cursor cursor = resolver.query(row, new String[] {MediaStore.Images.Media._ID},
                    match, identity, null)) {
                if (cursor == null || cursor.moveToFirst())
                    throw new IOException("could not confirm removal of the owned fixture row");
            }
            if (!ledger.edit().remove(label).commit()) throw new IOException("could not update fixture ledger");
        }
    }

    private static Intent insertPair(ContentResolver resolver, SharedPreferences ledger) throws IOException {
        long[] ids = new long[LABELS.length];
        try {
            for (int i = 0; i < LABELS.length; i++) ids[i] = insert(resolver, ledger, LABELS[i], COLORS[i]);
            if (ids[0] == ids[1]) throw new IOException("fixture row IDs collided");
            // IDs are only comparison metadata; no content URI, flags, or access is handed off.
            return new Intent().putExtra("lutinrs.fixture.photo_ids", ids);
        } catch (IOException | RuntimeException primary) {
            try { clearOwned(resolver, ledger); }
            catch (IOException | RuntimeException secondary) { primary.addSuppressed(secondary); }
            throw primary;
        }
    }

    private static long insert(ContentResolver resolver, SharedPreferences ledger, String label, int color)
            throws IOException {
        ContentValues values = new ContentValues();
        values.put(MediaStore.Images.Media.DISPLAY_NAME, label);
        values.put(MediaStore.Images.Media.MIME_TYPE, "image/png");
        values.put(MediaStore.Images.Media.RELATIVE_PATH, PATH);
        values.put(MediaStore.Images.Media.IS_PENDING, 1);
        Uri uri = resolver.insert(IMAGES, values);
        if (uri == null) throw new IOException("fixture image insert returned no URI");
        long id = ContentUris.parseId(uri);
        if (id <= 0 || !ledger.edit().putLong(label, id).commit()) {
            resolver.delete(uri, null, null);
            throw new IOException("could not record owned fixture row");
        }

        Bitmap bitmap = Bitmap.createBitmap(48, 48, Bitmap.Config.ARGB_8888);
        try {
            bitmap.eraseColor(color);
            try (OutputStream stream = resolver.openOutputStream(uri, "w")) {
                if (stream == null || !bitmap.compress(Bitmap.CompressFormat.PNG, 100, stream))
                    throw new IOException("could not encode fixed PNG");
            }
        } finally {
            bitmap.recycle();
        }
        ContentValues ready = new ContentValues();
        ready.put(MediaStore.Images.Media.IS_PENDING, 0);
        if (resolver.update(uri, ready, null, null) != 1) throw new IOException("fixture image publish did not update one row");
        try (android.database.Cursor cursor = resolver.query(uri,
                new String[] {MediaStore.Images.Media._ID, MediaStore.Images.Media.IS_PENDING,
                        MediaStore.Images.Media.DISPLAY_NAME, MediaStore.Images.Media.MIME_TYPE},
                null, null, null)) {
            if (cursor == null || !cursor.moveToFirst() || cursor.getLong(0) != id || cursor.getInt(1) != 0
                    || !label.equals(cursor.getString(2)) || !"image/png".equals(cursor.getString(3))
                    || cursor.moveToNext()) {
                throw new IOException("fixture did not expose its published row to the owner");
            }
        }
        return id;
    }
}
