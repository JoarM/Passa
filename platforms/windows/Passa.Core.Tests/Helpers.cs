using System.Collections.Concurrent;
using System.Diagnostics;
using Passa.Core;

namespace Passa.Core.Tests;

/// Collects events from the core's event thread.
sealed class Listener : EventListener
{
    readonly BlockingCollection<Event> events = new();

    public void OnEvent(Event @event) => events.Add(@event);

    /// Waits for the first event `pick` returns a value for.
    public T WaitFor<T>(Func<Event, T?> pick) where T : class
    {
        var seen = new List<Event>();
        var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(30);
        while (true)
        {
            var left = deadline - DateTime.UtcNow;
            if (left <= TimeSpan.Zero || !events.TryTake(out var e, left))
            {
                throw new TimeoutException(
                    "No matching event. Seen:\n" + string.Join("\n", seen));
            }
            seen.Add(e);
            if (pick(e) is { } found)
            {
                return found;
            }
        }
    }
}

/// The key store, in memory. The Windows app will use DPAPI.
sealed class MemorySecrets : SecretStore
{
    readonly ConcurrentDictionary<string, byte[]> values = new();

    public int Count => values.Count;

    public byte[]? Get(string key) => values.TryGetValue(key, out var v) ? v : null;

    public void Set(string key, byte[] value) => values[key] = value;

    public void Delete(string key) => values.TryRemove(key, out _);
}

/// A temporary folder, deleted afterwards.
sealed class TempDir : IDisposable
{
    public string Path { get; } =
        System.IO.Path.Combine(System.IO.Path.GetTempPath(), "passa-test-" + Guid.NewGuid().ToString("N"));

    public TempDir() => Directory.CreateDirectory(Path);

    public string Join(params string[] parts) =>
        System.IO.Path.Combine([Path, .. parts]);

    public void Dispose()
    {
        try { Directory.Delete(Path, recursive: true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
    }
}

static class Setup
{
    /// A node on loopback with no network discovery.
    public static CoreConfig Config(string dataDir, string name, string? receiveFolder) => new(
        DataDir: dataDir,
        DefaultDeviceName: name,
        DeviceType: DeviceType.Desktop,
        Os: "windows",
        AppVersion: "0.0.0-test",
        Discovery: DiscoveryMode.External,
        BindAddress: "127.0.0.1",
        Port: 0,
        DefaultReceiveFolder: receiveFolder);

    public static ushort WaitForPort(PassaCore core)
    {
        for (var i = 0; i < 400; i++)
        {
            if (core.ThisDevice().Port is { } port)
            {
                return port;
            }
            Thread.Sleep(25);
        }
        throw new TimeoutException("the core didn't start listening");
    }

    /// Connects by address and returns the device it found.
    public static Device Connect(PassaCore core, Listener events, ushort port)
    {
        core.ConnectAddress($"127.0.0.1:{port}");
        return events.WaitFor(e => (e as Event.DeviceFound)?.Device);
    }
}

/// A passa-cli process: the other device.
sealed class Cli : IDisposable
{
    readonly Process process;
    readonly BlockingCollection<string> lines = new();
    readonly List<string> output = new();

    /// passa-cli, built by scripts/build-windows.ps1. PASSA_CLI overrides it.
    static string Binary
    {
        get
        {
            var fromEnv = Environment.GetEnvironmentVariable("PASSA_CLI");
            if (!string.IsNullOrEmpty(fromEnv))
            {
                return fromEnv;
            }
            var recorded = System.IO.Path.Combine(AppContext.BaseDirectory, "passa-cli-path.txt");
            return File.ReadAllText(recorded).Trim();
        }
    }

    Cli(string dataDir, string name, IEnumerable<string> command)
    {
        var start = new ProcessStartInfo(Binary)
        {
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            RedirectStandardInput = true,
            UseShellExecute = false,
        };
        foreach (var arg in new[]
        {
            "--data-dir", dataDir, "--bind", "127.0.0.1", "--port", "0",
            "--no-mdns", "--no-udp", "--name", name,
        }.Concat(command))
        {
            start.ArgumentList.Add(arg);
        }
        process = Process.Start(start) ?? throw new InvalidOperationException("passa-cli didn't start");
        process.OutputDataReceived += (_, e) => { if (e.Data != null) { lines.Add(e.Data); } };
        process.ErrorDataReceived += (_, e) => { if (e.Data != null) { lock (output) { output.Add("stderr: " + e.Data); } } };
        process.BeginOutputReadLine();
        process.BeginErrorReadLine();
    }

    /// `passa-cli listen`, accepting everything. Returns the node and its port.
    public static (Cli, ushort) Listen(string dataDir, string folder, bool once = true)
    {
        var args = new List<string> { "listen", "--folder", folder, "--accept-all" };
        if (once)
        {
            args.Add("--once");
        }
        var cli = new Cli(dataDir, "Cli", args);
        var line = cli.WaitForLine("Listening on port ");
        return (cli, ushort.Parse(line[(line.LastIndexOf(' ') + 1)..]));
    }

    /// `passa-cli send <address> <paths>`.
    public static Cli Send(string dataDir, ushort port, params string[] paths) =>
        new(dataDir, "Cli", new[] { "send", $"127.0.0.1:{port}" }.Concat(paths));

    public string WaitForLine(string text)
    {
        var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(30);
        while (true)
        {
            var left = deadline - DateTime.UtcNow;
            if (left <= TimeSpan.Zero || !lines.TryTake(out var line, left))
            {
                throw new TimeoutException($"passa-cli printed no line containing \"{text}\". Output:\n{Output}");
            }
            lock (output) { output.Add(line); }
            if (line.Contains(text))
            {
                return line;
            }
        }
    }

    /// Waits for the process to exit and returns its exit code.
    public int WaitForExit()
    {
        if (!process.WaitForExit(30_000))
        {
            throw new TimeoutException($"passa-cli didn't exit. Output:\n{Output}");
        }
        process.WaitForExit(); // flushes the output readers
        return process.ExitCode;
    }

    public string Output
    {
        get
        {
            while (lines.TryTake(out var line)) { lock (output) { output.Add(line); } }
            lock (output) { return string.Join("\n", output); }
        }
    }

    public void Dispose()
    {
        try { if (!process.HasExited) { process.Kill(); } } catch (InvalidOperationException) { }
        process.Dispose();
    }
}
