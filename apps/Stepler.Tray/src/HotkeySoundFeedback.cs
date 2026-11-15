using System.Text.Json;

namespace Stepler.Tray;

internal sealed class HotkeySoundFeedback(Action requestSound)
{
    private const int RecentReceiptLimit = 128;
    private readonly Queue<string> _recentReceipts = new();
    private readonly HashSet<string> _seenReceipts = new(StringComparer.Ordinal);

    public void Handle(string line, bool enabled)
    {
        string? receiptId;
        try
        {
            using var document = JsonDocument.Parse(line);
            var root = document.RootElement;
            if (root.ValueKind != JsonValueKind.Object
                || ReadString(root, "state") != "HotkeyReceived"
                || ReadString(root, "trigger") is not ("Pause" or "ScrollLock"))
            {
                return;
            }

            receiptId = ReadString(root, "operation_id");
        }
        catch (JsonException)
        {
            return;
        }

        if (string.IsNullOrWhiteSpace(receiptId) || !_seenReceipts.Add(receiptId))
        {
            return;
        }

        _recentReceipts.Enqueue(receiptId);
        if (_recentReceipts.Count > RecentReceiptLimit)
        {
            _seenReceipts.Remove(_recentReceipts.Dequeue());
        }

        if (enabled)
        {
            requestSound();
        }
    }

    private static string? ReadString(JsonElement root, string property) =>
        root.TryGetProperty(property, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;
}
