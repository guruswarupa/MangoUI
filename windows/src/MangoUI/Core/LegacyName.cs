using System.Diagnostics;
using System.IO;
using System.Text.RegularExpressions;
using Microsoft.Win32;

namespace MangoUI.Core;

/// <summary>
/// The app used to be called PearUI. This carries an existing install over to the new name: settings and data, the start-up
/// entry, the Command Prompt aliases and the terminal backup, and then removes what is left of the old copy.
/// Safe to run at every start: each step does nothing once there is nothing old left.
/// The old names in this file are the point of it and must not be renamed.
/// </summary>
internal static partial class LegacyName
{
    private const string Old = "PearUI";
    private const string New = "MangoUI";
    private const string OldMutex = "PearUI.SingleInstance.v1";
    private const string OldQuitEvent = "PearUI.Quit.v1";

    private static string Roaming => Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
    private static string Local => Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);

    public static void Migrate()
    {
        // A test or screenshot profile must never touch the real one.
        if (Environment.GetEnvironmentVariable("MANGO_DATA") != null) return;
        if (!QuitOldCopy()) return;   // still running: its files are in use, so try again at the next start

        Try(() => MergeMove(Path.Combine(Roaming, Old), Path.Combine(Roaming, New)));
        Try(() => MergeMove(Path.Combine(Local, Old), Path.Combine(Local, New), skip: "app"));
        Try(() => RewriteSavedPaths(Path.Combine(Roaming, New)));
        Try(RenameTerminalBackups);
        if (PackageIdentity.IsPackaged) return;   // the Store build declares its own start-up task and installs nothing else

        Try(MoveCommandPromptSetup);
        Try(ReplaceStartupEntries);
        Try(RemoveOldProgram);
    }

    private static void Try(Action step) { try { step(); } catch (Exception ex) { Debug.WriteLine("Rename step failed: " + ex.Message); } }

    /// <summary>Asks a running PearUI to quit (which also gives the taskbar back). False if it is still there afterwards.</summary>
    private static bool QuitOldCopy()
    {
        try
        {
            if (!Mutex.TryOpenExisting(OldMutex, out var running)) return true;
            running.Dispose();
            if (EventWaitHandle.TryOpenExisting(OldQuitEvent, out var quit)) using (quit) quit.Set();
            for (int i = 0; i < 100; i++)
            {
                Thread.Sleep(100);
                if (!Mutex.TryOpenExisting(OldMutex, out var still)) { Thread.Sleep(500); return true; }
                still.Dispose();
            }
            return false;
        }
        catch { return true; }
    }

    private static void RewriteSavedPaths(string folder)
    {
        if (!Directory.Exists(folder)) return;
        foreach (var file in Directory.GetFiles(folder, "*.json"))
        {
            string text = File.ReadAllText(file);
            string changed = RewritePaths(text);
            if (changed != text) File.WriteAllText(file, changed);
        }
    }

    private static void RenameTerminalBackups()
    {
        foreach (var file in TerminalSetup.SettingsFiles())
        {
            string old = file + ".pearui-backup", target = file + ".mangoui-backup";
            if (File.Exists(old) && !File.Exists(target)) File.Move(old, target);
        }
    }

    private static void MoveCommandPromptSetup()
    {
        const string stateRoot = @"Software\";
        using (var old = Registry.CurrentUser.OpenSubKey(stateRoot + Old))
        {
            if (old != null)
            {
                using var target = Registry.CurrentUser.CreateSubKey(stateRoot + New);
                foreach (var name in old.GetValueNames())
                    if (target.GetValue(name) == null) target.SetValue(name, old.GetValue(name), old.GetValueKind(name));
            }
        }
        Registry.CurrentUser.DeleteSubKeyTree(stateRoot + Old, false);

        using var cmd = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Command Processor", true);
        string oldAliases = Path.Combine(Local, Old, "app", "aliases.doskey");
        string newAliases = Path.Combine(Local, New, "app", "aliases.doskey");
        if (cmd?.GetValue("AutoRun") is not string autoRun || !autoRun.Contains(oldAliases, StringComparison.OrdinalIgnoreCase)) return;
        if (!File.Exists(newAliases))
        {
            Directory.CreateDirectory(Path.GetDirectoryName(newAliases)!);
            File.Copy(oldAliases, newAliases);
        }
        cmd.SetValue("AutoRun", autoRun.Replace(oldAliases, newAliases, StringComparison.OrdinalIgnoreCase));
    }

    private static void ReplaceStartupEntries()
    {
        string shortcut = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Startup), Old + ".lnk");
        bool had = File.Exists(shortcut) || Run("schtasks.exe", $"/Query /TN \"{Old}\"") == 0;
        if (!had) return;

        Run("schtasks.exe", $"/Delete /TN \"{Old}\" /F");
        File.Delete(shortcut);
        SettingsStore.Load();
        StartupManager.Apply(SettingsStore.Current.StartWithWindows);
    }

    private static void RemoveOldProgram()
    {
        File.Delete(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), Old + ".lnk"));

        string app = Path.Combine(Local, Old, "app");
        if (!Directory.Exists(app) || AppContext.BaseDirectory.StartsWith(app + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)) return;
        // Only once the new program is installed: until then the old one is all the user has.
        if (!File.Exists(Path.Combine(Local, New, "app", New + ".dll")) && !File.Exists(Path.Combine(Local, New, "app", New + ".exe"))) return;
        Directory.Delete(app, true);
        string root = Path.Combine(Local, Old);
        if (!Directory.EnumerateFileSystemEntries(root).Any()) Directory.Delete(root);
    }

    private static int Run(string program, string args)
    {
        using var p = Process.Start(new ProcessStartInfo(program, args)
        {
            CreateNoWindow = true, UseShellExecute = false, RedirectStandardOutput = true, RedirectStandardError = true,
        });
        p.StandardOutput.ReadToEnd(); p.StandardError.ReadToEnd();
        p.WaitForExit(15000);
        return p.ExitCode;
    }
}
