using System.Text.Json;

namespace Passa.Windows;

/// <summary>
/// The Windows app's own small state, next to the core's settings: things
/// the core doesn't need to know, such as whether the first run is done.
/// </summary>
public sealed class AppState
{
    public bool FirstRunDone { get; set; }

    /// <summary>Whether the "still running in the tray" tip was shown.</summary>
    public bool TrayTipShown { get; set; }

    static string PathIn(string dataFolder) => Path.Combine(dataFolder, "windows-app.json");

    public static AppState Load(string dataFolder)
    {
        try
        {
            var path = PathIn(dataFolder);
            if (File.Exists(path))
            {
                return JsonSerializer.Deserialize<AppState>(File.ReadAllText(path)) ?? new AppState();
            }
        }
        catch (Exception e) when (e is IOException or JsonException or UnauthorizedAccessException)
        {
            // Start over: losing this only shows the welcome screen again.
        }
        return new AppState();
    }

    public void Save(string dataFolder)
    {
        try
        {
            Directory.CreateDirectory(dataFolder);
            var path = PathIn(dataFolder);
            var temp = path + ".tmp";
            File.WriteAllText(temp, JsonSerializer.Serialize(this));
            File.Move(temp, path, overwrite: true);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            // Not worth bothering the user about.
        }
    }
}
