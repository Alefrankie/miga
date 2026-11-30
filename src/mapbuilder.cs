using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Text.RegularExpressions;

// Builds the folder tree from the scanner's map output. It follows the same rules the
// PowerShell version did, node for node; it exists because doing that per node in
// PowerShell took minutes on folders with hundreds of thousands of files.
public class MigaNode {
    public string path;
    public string name;
    public bool dir;
    public long bytes;
    public bool cargo;
    public bool buildRoot;
    public string installer;
    public object stamp;
    public bool @protected;
    public bool managed;
    public string installation;
    public bool library;
    public bool hasManaged;
    public bool hasProtected;
    public bool hasReview;
    public string copyPath;
    public bool copyVerified;
    public bool keptOriginal;
    public string group;
    public bool appCache;
    public List<object> children;
}

public class MigaMapResult {
    public Hashtable Nodes;
    public Hashtable Copies;
    public string Warnings = "0";
    public string Links = "0";
}

public static class MigaMap {
    static readonly Regex InstallerName = new Regex("(?:setup|installer|instalador)(?=[._ -]|[0-9])", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
    static readonly Regex CopySuffix = new Regex(@"(?:(?:\s+-\s+|\s+)Copy(?:\s*\(\d+\))?)+$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
    static readonly HashSet<string> Packages = new HashSet<string>(StringComparer.OrdinalIgnoreCase) { ".msi", ".msix", ".msixbundle", ".appx", ".appxbundle" };

    // Path.GetDirectoryName re-validates the whole path on every call in .NET Framework,
    // which dominated the build. The scanner's paths are already full, normalised paths.
    static string Parent(string path) {
        if (path == null || path.Length <= 3) return null;
        int cut = path.LastIndexOf('\\');
        if (cut < 0) return null;
        if (cut == 2 && path[1] == ':') return path.Substring(0, 3);
        return path.Substring(0, cut);
    }

    static string Name(string path) {
        int cut = path.LastIndexOf('\\');
        return cut < 0 ? path : path.Substring(cut + 1);
    }

    static string Extension(string name) {
        try { return Path.GetExtension(name); } catch { return ""; }
    }

    public static string OriginalCopyPath(string path) {
        string stem = Path.GetFileNameWithoutExtension(path);
        string trimmed = CopySuffix.Replace(stem, "");
        if (trimmed.Length > 0 && trimmed != stem) {
            return Path.Combine(Path.GetDirectoryName(path), trimmed + Path.GetExtension(path));
        }
        return null;
    }

    static List<MigaNode> ByDepth(Hashtable nodes) {
        var list = new List<MigaNode>(nodes.Count);
        foreach (DictionaryEntry e in nodes) list.Add((MigaNode)e.Value);
        list.Sort((a, b) => b.path.Length.CompareTo(a.path.Length));
        return list;
    }

    // Lets PowerShell read Windows usage on its own thread while the tree is built.
    public static System.Threading.Tasks.Task<MigaMapResult> BuildAsync(string text, string root, IDictionary installed, string[] managedRoots) {
        return System.Threading.Tasks.Task.Run(() => Build(text, root, installed, managedRoots));
    }

    public static MigaMapResult Build(string text, string root, IDictionary installed, string[] managedRoots) {
        var result = new MigaMapResult();
        var nodes = new Hashtable(StringComparer.OrdinalIgnoreCase);
        var copies = new Dictionary<string, List<object>>(StringComparer.OrdinalIgnoreCase);
        foreach (string raw in text.Split('\n')) {
            string[] f = raw.TrimEnd('\r').Split(new[] { '\t' }, 3);
            if (f.Length != 3) continue;
            string path = f[2];
            switch (f[0]) {
                case "D":
                case "F": {
                    bool isDir = f[0] == "D";
                    long size = 0;
                    if (!isDir) long.TryParse(f[1], out size);
                    nodes[path] = new MigaNode {
                        path = path,
                        name = Name(path),
                        dir = isDir,
                        bytes = size,
                        cargo = isDir && f[1] == "1",
                        children = isDir ? new List<object>() : null
                    };
                    break;
                }
                case "C": {
                    var node = nodes[path] as MigaNode;
                    if (node != null) node.group = f[1];
                    List<object> members;
                    if (!copies.TryGetValue(f[1], out members)) copies[f[1]] = members = new List<object>();
                    members.Add(path);
                    break;
                }
                case "S":
                    result.Warnings = f[1];
                    result.Links = f[2];
                    break;
            }
        }
        var byDepth = ByDepth(nodes);
        foreach (MigaNode node in byDepth) {
            if (string.Equals(node.path, root, StringComparison.OrdinalIgnoreCase)) continue;
            var parent = nodes[Parent(node.path) ?? ""] as MigaNode;
            if (parent == null) continue;
            parent.children.Add(node);
            parent.bytes += node.bytes;
        }
        // PowerShell hashtables compare keys with culture rules, slow on hot lookups.
        var installs = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (DictionaryEntry e in installed) installs[(string)e.Key] = (string)e.Value;
        var bases = new List<string>();
        foreach (string m in managedRoots) if (!string.IsNullOrEmpty(m)) bases.Add(m.TrimEnd('\\') + "\\");
        // Installation owner of each folder, memoised so each directory is resolved once.
        var owners = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        Func<string, string> findInstallation = null;
        findInstallation = p => {
            if (string.IsNullOrEmpty(p)) return null;
            string known;
            if (owners.TryGetValue(p, out known)) return known;
            string owner; if (!installs.TryGetValue(p, out owner)) owner = findInstallation(Parent(p));
            owners[p] = owner;
            return owner;
        };
        foreach (MigaNode node in byDepth) {
            if (!node.dir) {
                var parent = nodes[Parent(node.path) ?? ""] as MigaNode;
                node.cargo = parent != null && parent.cargo;
            }
            node.installation = findInstallation(node.path);
            bool isManaged = false;
            foreach (string b in bases) {
                if (string.Equals(node.path + "\\", b, StringComparison.OrdinalIgnoreCase) || node.path.StartsWith(b, StringComparison.OrdinalIgnoreCase)) { isManaged = true; break; }
            }
            node.managed = isManaged || node.installation != null;
            string ext = Extension(node.name);
            node.library = !node.dir && (ext.Equals(".dll", StringComparison.OrdinalIgnoreCase) || ext.Equals(".ocx", StringComparison.OrdinalIgnoreCase));
            node.@protected = node.managed || (!node.dir && (ext.Equals(".sys", StringComparison.OrdinalIgnoreCase) || ext.Equals(".drv", StringComparison.OrdinalIgnoreCase)));
            if (!node.dir && !node.cargo && !node.@protected) {
                if (Packages.Contains(ext)) node.installer = "Paquete";
                else if (ext.Equals(".exe", StringComparison.OrdinalIgnoreCase) && InstallerName.IsMatch(node.name)) node.installer = "Posible";
            }
            if (node.dir && node.cargo) {
                var parent = nodes[Parent(node.path) ?? ""] as MigaNode;
                node.buildRoot = string.Equals(node.path, root, StringComparison.OrdinalIgnoreCase) || parent == null || !parent.cargo;
            }
        }
        foreach (MigaNode node in byDepth) {
            if (node.dir || node.name.IndexOf(' ') < 0) continue;
            node.copyPath = OriginalCopyPath(node.path);
            if (node.copyPath == null || node.group == null) continue;
            var original = nodes[node.copyPath] as MigaNode;
            if (original != null && original.group == node.group) {
                node.copyVerified = true;
                original.keptOriginal = true;
            }
        }
        MarkAppCaches(nodes);
        result.Nodes = nodes;
        result.Copies = new Hashtable(StringComparer.OrdinalIgnoreCase);
        foreach (var pair in copies) result.Copies[pair.Key] = pair.Value.ToArray();
        return result;
    }

    // Duplicate groups arrive after the map is shown. Mark them and re-check copy names.
    public static int ApplyDuplicates(Hashtable nodes, Hashtable copies, string text) {
        int found = 0;
        foreach (string raw in text.Split('\n')) {
            string[] f = raw.TrimEnd('\r').Split(new[] { '\t' }, 3);
            if (f.Length != 3 || f[0] != "C") continue;
            var node = nodes[f[2]] as MigaNode;
            if (node == null) continue;
            node.group = f[1];
            var members = new List<object>();
            var known = copies[f[1]] as object[];
            if (known != null) members.AddRange(known);
            members.Add(f[2]);
            copies[f[1]] = members.ToArray();
            found++;
        }
        if (found == 0) return 0;
        foreach (DictionaryEntry e in nodes) {
            var node = (MigaNode)e.Value;
            if (node.dir || node.group == null || node.name.IndexOf(' ') < 0) continue;
            node.copyPath = OriginalCopyPath(node.path);
            if (node.copyPath == null) continue;
            var original = nodes[node.copyPath] as MigaNode;
            if (original != null && original.group == node.group) {
                node.copyVerified = true;
                original.keptOriginal = true;
            }
        }
        return found;
    }
    // Cache folders that Chromium and Electron apps (VS Code, Chrome, Edge, Discord, Slack,
    // Teams...) rebuild on their own. Inside AppData they are the only part of an otherwise
    // protected application folder that Miga offers for review; settings stay protected.
    static readonly HashSet<string> CacheNames = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
        "Cache", "Cache_Data", "CachedData", "CachedExtensionVSIXs", "CachedProfilesData", "Code Cache", "GPUCache",
        "DawnCache", "DawnGraphiteCache", "DawnWebGPUCache", "GrShaderCache", "GraphiteDawnCache", "ShaderCache",
        "CacheStorage", "ScriptCache", "Crashpad", "logs", "Service Worker"
    };

    static void MarkAppCaches(Hashtable nodes) {
        foreach (DictionaryEntry e in nodes) {
            var node = (MigaNode)e.Value;
            if (!node.dir || node.installation != null || !CacheNames.Contains(node.name)) continue;
            if (node.path.IndexOf("\\AppData\\", StringComparison.OrdinalIgnoreCase) < 0) continue;
            // A cache folder nested in another cache is covered by the outer one.
            var parent = nodes[Parent(node.path) ?? ""] as MigaNode;
            if (parent != null && parent.appCache) continue;
            node.appCache = true;
            var stack = new Stack<MigaNode>();
            stack.Push(node);
            while (stack.Count > 0) {
                var item = stack.Pop();
                item.managed = false;
                item.@protected = !item.dir && (Extension(item.name).Equals(".sys", StringComparison.OrdinalIgnoreCase) || Extension(item.name).Equals(".drv", StringComparison.OrdinalIgnoreCase));
                if (item != node) item.appCache = false;
                if (item.children != null) foreach (object child in item.children) stack.Push((MigaNode)child);
            }
        }
    }

    // Number of files inside a folder, for the inspector.
    public static long CountFiles(MigaNode node) {
        long count = 0;
        var stack = new Stack<MigaNode>();
        stack.Push(node);
        while (stack.Count > 0) {
            var item = stack.Pop();
            if (!item.dir) { count++; continue; }
            if (item.children != null) foreach (object child in item.children) stack.Push((MigaNode)child);
        }
        return count;
    }

    // Same answer mapState gives right after a scan, when nothing is kept, confirmed or in use yet.
    static bool Review(MigaNode node, ICollection<string> safe) {
        if (node.@protected || node.hasManaged) return false;
        if (node.keptOriginal) return false;
        if (node.copyPath != null) return node.copyVerified;
        if (node.group != null) return true;
        if (safe.Contains(node.path)) return false;
        if (node.buildRoot || node.appCache || node.installer != null || node.library) return true;
        return node.hasReview;
    }

    public static void Propagate(Hashtable nodes, string root, ICollection<string> safe) {
        foreach (MigaNode node in ByDepth(nodes)) {
            if (string.Equals(node.path, root, StringComparison.OrdinalIgnoreCase)) continue;
            var parent = nodes[Parent(node.path) ?? ""] as MigaNode;
            if (parent == null) continue;
            if (node.@protected || node.hasProtected) parent.hasProtected = true;
            if (node.managed || node.hasManaged) parent.hasManaged = true;
            if (Review(node, safe)) parent.hasReview = true;
        }
    }
}
