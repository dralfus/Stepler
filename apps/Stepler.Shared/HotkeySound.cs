using System.Media;
using System.Text.Json;

namespace Stepler.Shared;

internal static class HotkeySound
{
    public static string SettingsPath() => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Stepler", "settings.json");

    public static bool IsEnabledInSavedSettings()
    {
        var path = SettingsPath();
        if (!File.Exists(path))
        {
            return true;
        }

        using var settings = JsonDocument.Parse(File.ReadAllText(path));
        return !settings.RootElement.TryGetProperty("HotkeySoundEnabled", out var enabled)
            || enabled.ValueKind != JsonValueKind.False;
    }

    public static void QueuePlayback(Action<string> log, Func<bool>? isEnabled = null)
    {
        _ = Task.Run(() =>
        {
            try
            {
                if (isEnabled is not null && !isEnabled())
                {
                    return;
                }

                using var sound = OpenSound();
                using var player = new SoundPlayer(sound);
                player.PlaySync();
            }
            catch (Exception error)
            {
                log($"hotkey sound playback error: {error.Message}");
            }
        });
    }

    private static Stream OpenSound()
    {
        foreach (var location in new[]
        {
            Environment.SpecialFolder.LocalApplicationData,
            Environment.SpecialFolder.ProgramFilesX86,
            Environment.SpecialFolder.ProgramFiles,
        })
        {
            var folder = Environment.GetFolderPath(location);
            if (string.IsNullOrEmpty(folder))
            {
                continue;
            }

            var path = Path.Combine(folder, "Yandex", "Punto Switcher", "Sounds", "replace.wav");
            if (File.Exists(path))
            {
                return File.OpenRead(path);
            }
        }

        return typeof(HotkeySound).Assembly.GetManifestResourceStream("Stepler.HotkeyAccepted.wav")
            ?? throw new InvalidOperationException("The embedded hotkey sound is missing.");
    }
}
