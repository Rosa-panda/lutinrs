// Verification-only app-specific locale state.
package android.app;
public final class LocaleManager {
    private android.os.LocaleList selected = android.os.LocaleList.forLanguageTags("");
    public android.os.LocaleList getApplicationLocales() { return selected; }
    public void setApplicationLocales(android.os.LocaleList selected) { this.selected=selected; }
}
