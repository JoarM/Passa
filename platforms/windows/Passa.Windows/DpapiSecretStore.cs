using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using Passa.Core;

namespace Passa.Windows;

/// <summary>
/// Keeps secrets (the device's private key) encrypted with DPAPI for the
/// current Windows user, one file per key (architecture.md §5.2). Only the
/// same user on the same PC can decrypt them.
/// </summary>
public sealed partial class DpapiSecretStore : SecretStore
{
    // Mixed into the encryption, so other apps using DPAPI for the same
    // user can't decrypt Passa's files by accident.
    static readonly byte[] Entropy = Encoding.UTF8.GetBytes("Passa secret store v1");

    readonly string folder;

    public DpapiSecretStore(string folder)
    {
        this.folder = folder;
    }

    [GeneratedRegex("^[a-z0-9][a-z0-9-]{0,63}$")]
    private static partial Regex KeyPattern();

    string PathFor(string key)
    {
        if (!KeyPattern().IsMatch(key))
        {
            throw new StorageException.InvalidPath($"invalid secret name: {key}");
        }
        return Path.Combine(folder, key + ".bin");
    }

    public byte[]? Get(string key)
    {
        var path = PathFor(key);
        try
        {
            if (!File.Exists(path))
            {
                return null;
            }
            return ProtectedData.Unprotect(File.ReadAllBytes(path), Entropy, DataProtectionScope.CurrentUser);
        }
        catch (CryptographicException e)
        {
            // Wrong user, or the file was copied from another PC.
            throw new StorageException.Io($"the key store can't be decrypted: {e.Message}");
        }
        catch (IOException e)
        {
            throw new StorageException.Io(e.Message);
        }
    }

    public void Set(string key, byte[] value)
    {
        var path = PathFor(key);
        try
        {
            Directory.CreateDirectory(folder);
            var encrypted = ProtectedData.Protect(value, Entropy, DataProtectionScope.CurrentUser);
            // Write to a temporary file first, so a crash never leaves half a key.
            var temp = path + ".tmp";
            File.WriteAllBytes(temp, encrypted);
            File.Move(temp, path, overwrite: true);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or CryptographicException)
        {
            throw new StorageException.Io(e.Message);
        }
    }

    public void Delete(string key)
    {
        var path = PathFor(key);
        try
        {
            File.Delete(path);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            throw new StorageException.Io(e.Message);
        }
    }
}
