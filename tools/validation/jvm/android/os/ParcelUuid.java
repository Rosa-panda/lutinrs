// Host-only value-semantic fixture, not Android framework code.
package android.os;
public record ParcelUuid(java.util.UUID value) {
    public java.util.UUID getUuid() { return value; }
}
