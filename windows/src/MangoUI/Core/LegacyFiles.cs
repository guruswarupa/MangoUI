using System.IO;
using System.Text.RegularExpressions;

namespace MangoUI.Core;

/// <summary>The file work of carrying a PearUI install over (see LegacyName.cs), kept apart so it can be tested.</summary>
internal static partial class LegacyName
{
    /// <summary>
    /// Moves everything under <paramref name="from"/> into <paramref name="to"/>. A file that already exists at the
    /// destination wins and the old one is left where it is. <paramref name="skip"/> names a top-level folder to leave.
    /// </summary>
    internal static void MergeMove(string from, string to, string skip = null)
    {
        if (!Directory.Exists(from)) return;
        Directory.CreateDirectory(to);
        foreach (var file in Directory.GetFiles(from))
        {
            string target = Path.Combine(to, Path.GetFileName(file));
            if (!File.Exists(target)) try { File.Move(file, target); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
        foreach (var folder in Directory.GetDirectories(from))
        {
            string name = Path.GetFileName(folder);
            if (skip != null && name.Equals(skip, StringComparison.OrdinalIgnoreCase)) continue;
            MergeMove(folder, Path.Combine(to, name));
        }
        if (!Directory.EnumerateFileSystemEntries(from).Any()) try { Directory.Delete(from); } catch (IOException) { }
    }

    /// <summary>Saved settings hold full paths (custom icons, wallpapers) into the old folders.</summary>
    internal static string RewritePaths(string json) =>
        Regex.Replace(json, @"(?<=(?:Roaming|Local|APPDATA%)\\\\)" + "PearUI" + @"(?=\\\\|"")", "MangoUI", RegexOptions.IgnoreCase);
}
