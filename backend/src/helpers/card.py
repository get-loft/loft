# Ends with 0 when a graphics card of this computer can draw: it has each one Vulkan offers finish an empty piece of work
# on a queue for graphics. Says what it found. helpers/card.rs runs it.
import ctypes as c, glob, json, os, sys

P, U = c.c_void_p, c.c_uint32


class Info(c.Structure):
    """VkInstanceCreateInfo, and VkFenceCreateInfo, which is its start."""
    _fields_ = [("type", U), ("next", P), ("flags", U), ("app", P), ("layers", U), ("layer", P), ("exts", U), ("ext", P)]


class Queue(c.Structure):
    """VkDeviceQueueCreateInfo."""
    _fields_ = [("type", U), ("next", P), ("flags", U), ("family", U), ("count", U), ("priorities", P)]


class Device(c.Structure):
    """VkDeviceCreateInfo."""
    _fields_ = [("type", U), ("next", P), ("flags", U), ("queues", U), ("queue", P), ("layers", U), ("layer", P), ("exts", U), ("ext", P), ("features", P)]


def drivers():
    """Vulkan's loader, or the drivers it would load when it isn't installed: a job may bring the loader itself."""
    try:
        return [c.CDLL("libvulkan.so.1").vkGetInstanceProcAddr]
    except OSError:
        pass
    found = []
    for at in sorted(glob.glob("/etc/vulkan/icd.d/*.json") + glob.glob("/usr/share/vulkan/icd.d/*.json")):
        try:
            lib = json.load(open(at))["ICD"]["library_path"]
            lib = c.CDLL(os.path.join(os.path.dirname(at), lib) if "/" in lib else lib)
            # Which version of the loader's interface is spoken: some drivers want to be asked first.
            getattr(lib, "vk_icdNegotiateLoaderICDInterfaceVersion", lambda _: 0)(c.byref(U(5)))
            found.append(lib.vk_icdGetInstanceProcAddr)
        except (OSError, ValueError, KeyError, TypeError, AttributeError) as e:
            print(f"{at}: {e}")
    return found


def draws(get):
    get.restype, get.argtypes = P, [P, c.c_char_p]
    instance = P()

    def call(name, *args):
        at = get(instance, name.encode())
        if not at:
            raise OSError(f"{name} is missing")
        types = [type(a) if isinstance(a, c._SimpleCData) else P for a in args]
        return c.CFUNCTYPE(c.c_int32, *types)(at)(*[a if isinstance(a, c._SimpleCData) else c.cast(a, P) for a in args])

    def ok(name, *args):
        if (code := call(name, *args)) != 0:
            raise OSError(f"{name} answered {code}")

    ok("vkCreateInstance", c.pointer(Info(type=1)), P(), c.pointer(instance))
    n = U()
    ok("vkEnumeratePhysicalDevices", instance, c.pointer(n), P())
    cards = (P * n.value)()
    ok("vkEnumeratePhysicalDevices", instance, c.pointer(n), cards)
    for card in map(P, cards):
        about = (U * 1024)()
        call("vkGetPhysicalDeviceProperties", card, about)
        name = bytes(about)[20:276].split(b"\0")[0].decode(errors="replace")
        # VK_PHYSICAL_DEVICE_TYPE_CPU: the processor draws, as llvmpipe does.
        if about[4] == 4:
            print(f"{name}: not a graphics card")
            continue
        call("vkGetPhysicalDeviceQueueFamilyProperties", card, c.pointer(n), P())
        families = (U * 6 * n.value)()
        call("vkGetPhysicalDeviceQueueFamilyProperties", card, c.pointer(n), families)
        # VK_QUEUE_GRAPHICS_BIT.
        family = next((i for i, f in enumerate(families) if f[0] & 1), None)
        if family is None:
            print(f"{name}: only computes")
            continue
        try:
            one, device, queue, fence = c.c_float(1), P(), P(), c.c_uint64()
            wants = Queue(type=2, family=family, count=1, priorities=c.addressof(one))
            ok("vkCreateDevice", card, c.pointer(Device(type=3, queues=1, queue=c.addressof(wants))), P(), c.pointer(device))
            call("vkGetDeviceQueue", device, U(family), U(0), c.pointer(queue))
            ok("vkCreateFence", device, c.pointer(Info(type=8)), P(), c.pointer(fence))
            ok("vkQueueSubmit", queue, U(0), P(), fence)
            ok("vkWaitForFences", device, U(1), c.pointer(fence), U(1), c.c_uint64(5 * 10**9))
        except OSError as e:
            print(f"{name}: {e}")
            continue
        print(f"{name}: draws")
        return True
    return False


def main():
    found = drivers()
    if not found:
        print("there is no Vulkan driver")
    for get in found:
        try:
            if draws(get):
                return 0
        except OSError as e:
            print(e)
    return 1


code = main()
sys.stdout.flush()
# Not by way of the drivers' own clean-up, which may crash.
os._exit(code)
