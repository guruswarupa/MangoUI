using MangoUI.Core;
using Xunit;

namespace MangoUI.Tests;

public class LegacyNameTests
{
    [Fact]
    public void Old_files_are_moved_and_newer_ones_are_kept()
    {
        var root = Path.Combine(Path.GetTempPath(), "mango-rename-" + Guid.NewGuid().ToString("N"));
        string from = Path.Combine(root, "old"), to = Path.Combine(root, "new");
        try
        {
            Directory.CreateDirectory(Path.Combine(from, "cache"));
            Directory.CreateDirectory(Path.Combine(from, "app"));
            Directory.CreateDirectory(to);
            File.WriteAllText(Path.Combine(from, "settings.json"), "old");
            File.WriteAllText(Path.Combine(from, "shelf.json"), "shelf");
            File.WriteAllText(Path.Combine(from, "cache", "a.txt"), "a");
            File.WriteAllText(Path.Combine(from, "app", "program.exe"), "x");
            File.WriteAllText(Path.Combine(to, "settings.json"), "new");

            LegacyName.MergeMove(from, to, skip: "app");

            Assert.Equal("new", File.ReadAllText(Path.Combine(to, "settings.json")));
            Assert.Equal("shelf", File.ReadAllText(Path.Combine(to, "shelf.json")));
            Assert.Equal("a", File.ReadAllText(Path.Combine(to, "cache", "a.txt")));
            Assert.False(Directory.Exists(Path.Combine(from, "cache")));
            Assert.False(Directory.Exists(Path.Combine(to, "app")));
            Assert.True(File.Exists(Path.Combine(from, "app", "program.exe")));
        }
        finally { Directory.Delete(root, true); }
    }

    [Fact]
    public void Saved_paths_into_the_old_folders_are_repointed()
    {
        const string json = @"{""Icon"":""C:\\Users\\a\\AppData\\Roaming\\PearUI\\icons\\x.png"",""Own"":""D:\\code\\PearUI\\a.png""}";
        const string expected = @"{""Icon"":""C:\\Users\\a\\AppData\\Roaming\\MangoUI\\icons\\x.png"",""Own"":""D:\\code\\PearUI\\a.png""}";
        Assert.Equal(expected, LegacyName.RewritePaths(json));
    }
}
