// C++ shim that hosts the real Widevine CDM (libwidevinecdm.so) via its
// official interface (cdm::ContentDecryptionModule_11 + cdm::Host_11).
//
// We implement cdm::Host_11 (the compiler enforces every pure-virtual, so the
// vtable is correct-by-construction against the vendored Chromium header), load
// the CDM with dlopen (LoadLibraryExW on Windows), and expose a tiny C API to Rust:
//
//   ch_open(so_path)                       -> open + init the CDM
//   ch_challenge(init_data,len,out,outlen) -> CreateSessionAndGenerateRequest
//                                             → returns the license challenge
//   ch_update(license,len)                 -> UpdateSession (feed the license)
//   ch_decrypt(...)                        -> Decrypt one CENC buffer
//   ch_close()                             -> destroy the CDM + unload it
//
// No keys are extracted: the CDM keeps its device key sealed and does the
// challenge/decrypt internally. We only drive it through its public ABI.

#include "content_decryption_module.h"

#ifdef _WIN32
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#else
#include <dlfcn.h>
#endif
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <chrono>
#include <thread>
#include <string>
#include <vector>
#include <atomic>
#include <utility>
#include <mutex>
#include <condition_variable>

using namespace cdm;

namespace {

// Heap-backed cdm::Buffer the CDM uses for its outputs.
class HeapBuffer : public Buffer {
 public:
  explicit HeapBuffer(uint32_t cap) : data_(cap), size_(0) {}
  void Destroy() override { delete this; }
  uint32_t Capacity() const override { return static_cast<uint32_t>(data_.size()); }
  uint8_t* Data() override { return data_.data(); }
  void SetSize(uint32_t size) override { size_ = size; }
  uint32_t Size() const override { return size_; }
 private:
  std::vector<uint8_t> data_;
  uint32_t size_;
};

struct TimerEntry {
  std::chrono::steady_clock::time_point due;
  void* context;
};

class Host : public Host_11 {
 public:
  ContentDecryptionModule_11* cdm = nullptr;
  mutable std::mutex mu;
  std::condition_variable cv;

  // captured state (all guarded by mu)
  bool initialized = false, init_ok = false;
  std::string session_id;
  bool got_message = false;
  std::vector<uint8_t> challenge;
  bool rejected = false;
  std::string error;
  bool keys_changed = false;
  bool keys_usable = false;
  bool has_key_status = false;
  int closed_sessions = 0;
  KeyStatus key_status = kUsable;
  bool resolved = false;
  std::vector<TimerEntry> timers;
  std::vector<std::vector<uint8_t>> usable_kids;

  void fire_due_timers() {
    std::vector<void*> due;
    {
      std::lock_guard<std::mutex> lock(mu);
      const auto now = std::chrono::steady_clock::now();
      std::vector<TimerEntry> rest;
      rest.reserve(timers.size());
      for (const auto& t : timers) {
        if (t.due <= now) due.push_back(t.context);
        else rest.push_back(t);
      }
      timers.swap(rest);
    }
    for (void* ctx : due) {
      if (cdm) cdm->TimerExpired(ctx);
    }
  }

  // --- cdm::Host_11 ---
  Buffer* Allocate(uint32_t capacity) override { return new HeapBuffer(capacity); }
  void SetTimer(int64_t delay_ms, void* context) override {
    const int64_t clamped = delay_ms < 0 ? 0 : delay_ms;
    {
      std::lock_guard<std::mutex> lock(mu);
      timers.push_back({std::chrono::steady_clock::now() + std::chrono::milliseconds(clamped), context});
    }
    cv.notify_all();
  }
  Time GetCurrentWallTime() override {
    using namespace std::chrono;
    return duration<double>(system_clock::now().time_since_epoch()).count();
  }
  void OnInitialized(bool success) override {
    {
      std::lock_guard<std::mutex> lock(mu);
      initialized = true; init_ok = success;
    }
    cv.notify_all();
  }
  void OnResolveKeyStatusPromise(uint32_t, KeyStatus) override {
    {
      std::lock_guard<std::mutex> lock(mu);
      resolved = true;
    }
    cv.notify_all();
  }
  void OnResolveNewSessionPromise(uint32_t, const char* sid, uint32_t n) override {
    {
      std::lock_guard<std::mutex> lock(mu);
      session_id.assign(sid, n); resolved = true;
    }
    cv.notify_all();
  }
  void OnResolvePromise(uint32_t) override {
    {
      std::lock_guard<std::mutex> lock(mu);
      resolved = true;
    }
    cv.notify_all();
  }
  void OnRejectPromise(uint32_t, Exception, uint32_t, const char* msg, uint32_t n) override {
    {
      std::lock_guard<std::mutex> lock(mu);
      rejected = true; if (msg && n) error.assign(msg, n);
    }
    cv.notify_all();
  }
  void OnSessionMessage(const char*, uint32_t, MessageType, const char* msg, uint32_t n) override {
    {
      std::lock_guard<std::mutex> lock(mu);
      got_message = true; challenge.assign(reinterpret_cast<const uint8_t*>(msg),
                                           reinterpret_cast<const uint8_t*>(msg) + n);
    }
    cv.notify_all();
  }
  void OnSessionKeysChange(const char*, uint32_t, bool, const KeyInformation* keys,
                           uint32_t n) override {
    {
      std::lock_guard<std::mutex> lock(mu);
      keys_changed = true;
      for (uint32_t i = 0; i < n; ++i) {
        if (keys[i].status == kUsable && keys[i].key_id_size == 16) {
          std::vector<uint8_t> kid(keys[i].key_id, keys[i].key_id + 16);
          bool seen = false;
          for (const auto& existing : usable_kids) if (existing == kid) seen = true;
          if (!seen) usable_kids.push_back(kid);
        }
      }
      for (uint32_t i = 0; i < n; ++i) {
        if (keys[i].status == kUsable) {
          keys_usable = true;
        } else {
          has_key_status = true;
          key_status = keys[i].status;
        }
      }
    }
    cv.notify_all();
  }
  void OnExpirationChange(const char*, uint32_t, Time) override {}
  void OnSessionClosed(const char*, uint32_t) override {
    {
      std::lock_guard<std::mutex> lock(mu);
      closed_sessions++;
    }
    cv.notify_all();
  }
  void SendPlatformChallenge(const char*, uint32_t, const char*, uint32_t) override {}
  void EnableOutputProtection(uint32_t) override {}
  void QueryOutputProtectionStatus() override {}
  void OnDeferredInitializationDone(StreamType, Status) override {}
  FileIO* CreateFileIO(FileIOClient*) override { return nullptr; }
  void RequestStorageId(uint32_t version) override { (void)version; }
  void ReportMetrics(MetricName, uint64_t) override {}
};

Host* g_host = nullptr;
void* g_lib = nullptr;
bool g_module_initialized = false;

void* GetHost(int version, void* /*user_data*/) {
  if (version == Host_11::kVersion) return static_cast<Host_11*>(g_host);
  return nullptr;
}

// Tear down whatever ch_open set up, in reverse order. Safe to call on any
// partial state and more than once.
// Runs on the CDM worker thread: fires timers at their scheduled delay and waits
// on the condition variable until pred is met (pred reads h's fields under mu) or
// timeout_ms elapses. Returns true iff pred held.
template <typename Pred>
bool pump_until(Pred pred, int timeout_ms) {
  Host* h = g_host;
  if (!h) return false;
  const auto deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(timeout_ms);
  for (;;) {
    h->fire_due_timers();
    std::unique_lock<std::mutex> lock(h->mu);
    if (pred(*h)) return true;
    const auto now = std::chrono::steady_clock::now();
    if (now >= deadline) return false;
    auto wake = deadline;
    for (const auto& t : h->timers) {
      if (t.due < wake) wake = t.due;
    }
    h->cv.wait_until(lock, wake);
  }
}

void* load_lib(const char* path) {
#ifdef _WIN32
  int n = MultiByteToWideChar(CP_UTF8, 0, path, -1, nullptr, 0);
  if (n <= 0) return nullptr;
  std::vector<wchar_t> wide(static_cast<size_t>(n));
  if (MultiByteToWideChar(CP_UTF8, 0, path, -1, wide.data(), n) == 0) return nullptr;
  return reinterpret_cast<void*>(LoadLibraryExW(wide.data(), nullptr, LOAD_WITH_ALTERED_SEARCH_PATH));
#else
  return dlopen(path, RTLD_NOW | RTLD_GLOBAL);
#endif
}

void* lib_sym(void* lib, const char* name) {
#ifdef _WIN32
  return reinterpret_cast<void*>(GetProcAddress(reinterpret_cast<HMODULE>(lib), name));
#else
  return dlsym(lib, name);
#endif
}

void close_lib(void* lib) {
#ifdef _WIN32
  FreeLibrary(reinterpret_cast<HMODULE>(lib));
#else
  dlclose(lib);
#endif
}

void close_cdm() {
  if (g_host) {
    if (g_host->cdm) g_host->cdm->Destroy();
    g_host->cdm = nullptr;
    delete g_host;
    g_host = nullptr;
  }
  if (g_lib) {
    if (g_module_initialized) {
      auto deinit = reinterpret_cast<void (*)()>(lib_sym(g_lib, "DeinitializeCdmModule"));
      if (deinit) deinit();
    }
    close_lib(g_lib);
    g_lib = nullptr;
  }
  g_module_initialized = false;
}

}  // namespace

extern "C" {

// 0 = success. Closes any CDM opened before, so re-opening does not leak; on
// failure nothing is left open.
int ch_open(const char* so_path) {
  close_cdm();
  g_lib = load_lib(so_path);
  if (!g_lib) return 1;
  auto init = reinterpret_cast<void (*)()>(lib_sym(g_lib, "InitializeCdmModule_4"));
  auto create = reinterpret_cast<void* (*)(int, const char*, uint32_t, GetCdmHostFunc, void*)>(
      lib_sym(g_lib, "CreateCdmInstance"));
  if (!init || !create) { close_cdm(); return 2; }
  init();
  g_module_initialized = true;
  g_host = new Host();
  const char* ks = "com.widevine.alpha";
  void* inst = create(11, ks, static_cast<uint32_t>(strlen(ks)), GetHost, nullptr);
  if (!inst) { close_cdm(); return 3; }
  g_host->cdm = static_cast<ContentDecryptionModule_11*>(inst);
  g_host->cdm->Initialize(/*allow_distinctive_identifier=*/false,
                          /*allow_persistent_state=*/false,
                          /*use_hw_secure_codecs=*/false);
  pump_until([](Host& s) { return s.initialized; }, 10000);
  {
    std::lock_guard<std::mutex> lock(g_host->mu);
    if (g_host->initialized && g_host->init_ok) return 0;
  }
  close_cdm();
  return 4;
}

// Destroy the CDM instance and unload the library. A no-op when nothing is open.
void ch_close() { close_cdm(); }

// init_data = the CENC pssh box. Returns the license challenge in *out (malloc'd).
int ch_challenge(const uint8_t* init_data, uint32_t len, uint8_t** out, uint32_t* out_len) {
  Host* h = g_host;
  if (!h || !h->cdm) return 10;
  {
    std::lock_guard<std::mutex> lock(h->mu);
    h->usable_kids.clear();
  }
  std::string old_sid;
  int before_closed = 0;
  {
    std::lock_guard<std::mutex> lock(h->mu);
    old_sid = h->session_id;
    before_closed = h->closed_sessions;
  }
  if (!old_sid.empty()) {
    h->cdm->CloseSession(90, old_sid.c_str(), static_cast<uint32_t>(old_sid.size()));
    pump_until([before_closed](Host& s) { return s.closed_sessions != before_closed || s.rejected; }, 3000);
  }
  {
    std::lock_guard<std::mutex> lock(h->mu);
    h->session_id.clear();
    h->got_message = false; h->rejected = false; h->challenge.clear();
  }
  h->cdm->CreateSessionAndGenerateRequest(1, SessionType::kTemporary,
                                          InitDataType::kCenc, init_data, len);
  pump_until([](Host& s) { return s.got_message || s.rejected; }, 15000);

  std::vector<uint8_t> msg;
  {
    std::lock_guard<std::mutex> lock(h->mu);
    if (h->rejected) return 11;
    if (!h->got_message) return 12;
    msg = h->challenge;
  }
  *out_len = static_cast<uint32_t>(msg.size());
  *out = static_cast<uint8_t*>(malloc(*out_len));
  if (!*out) return 13;
  memcpy(*out, msg.data(), *out_len);
  return 0;
}

// Feed the license response back into the CDM. 0 only once a key is kUsable;
// a key change that leaves none usable returns 50 + its KeyStatus.
int ch_update(const uint8_t* license, uint32_t len) {
  Host* h = g_host;
  if (!h || !h->cdm) return 20;
  std::string sid;
  {
    std::lock_guard<std::mutex> lock(h->mu);
    h->keys_changed = false; h->keys_usable = false;
    h->has_key_status = false; h->rejected = false;
    sid = h->session_id;
  }
  if (sid.empty()) return 22;
  h->cdm->UpdateSession(2, sid.c_str(), static_cast<uint32_t>(sid.size()), license, len);
  pump_until([](Host& s) { return s.keys_usable || s.rejected; }, 15000);
  pump_until([](Host& s) { return s.rejected; }, 60);

  std::lock_guard<std::mutex> lock(h->mu);
  if (h->rejected) return 21;
  if (h->keys_usable) return 0;
  if (h->has_key_status) return 50 + static_cast<int>(h->key_status);
  return 22;
}

// Decrypt one CENC buffer (single-key, key_id from the pssh). Returns cleartext.
// subs = flattened [clear0, cipher0, clear1, cipher1, ...] (u32 each), num_subs pairs.
int ch_decrypt(const uint8_t* data, uint32_t data_size,
               const uint8_t* key_id, uint32_t key_id_size,
               const uint8_t* iv, uint32_t iv_size,
               const uint32_t* subs, uint32_t num_subs,
               uint32_t is_cbcs, uint32_t crypt_blocks, uint32_t skip_blocks,
               uint8_t** out, uint32_t* out_len) {
  if (!g_host || !g_host->cdm) return 30;
  std::vector<SubsampleEntry> subsamples;
  subsamples.reserve(num_subs);
  for (uint32_t i = 0; i < num_subs; ++i) {
    SubsampleEntry e;
    e.clear_bytes = subs[i * 2];
    e.cipher_bytes = subs[i * 2 + 1];
    subsamples.push_back(e);
  }
  InputBuffer_2 in;
  memset(&in, 0, sizeof(in));
  in.data = data; in.data_size = data_size;
  in.encryption_scheme = is_cbcs ? EncryptionScheme::kCbcs : EncryptionScheme::kCenc;
  in.pattern.crypt_byte_block = crypt_blocks;
  in.pattern.skip_byte_block = skip_blocks;
  in.key_id = key_id; in.key_id_size = key_id_size;
  in.iv = iv; in.iv_size = iv_size;
  in.subsamples = subsamples.empty() ? nullptr : subsamples.data();
  in.num_subsamples = num_subs;

  // DecryptedBlock + a Buffer come from the CDM/host; the CDM fills them.
  class Block : public DecryptedBlock {
   public:
    Buffer* buf = nullptr; int64_t ts = 0;
    void SetDecryptedBuffer(Buffer* b) override { buf = b; }
    Buffer* DecryptedBuffer() override { return buf; }
    void SetTimestamp(int64_t t) override { ts = t; }
    int64_t Timestamp() const override { return ts; }
  } block;

  Status s = g_host->cdm->Decrypt(in, &block);
  if (s != Status::kSuccess) return 31 + static_cast<int>(s);
  Buffer* b = block.DecryptedBuffer();
  if (!b) return 40;
  *out_len = b->Size();
  *out = static_cast<uint8_t*>(malloc(*out_len));
  memcpy(*out, b->Data(), *out_len);
  b->Destroy();
  return 0;
}

uint32_t ch_usable_key_id_count() {
  if (!g_host) return 0;
  std::lock_guard<std::mutex> lock(g_host->mu);
  return static_cast<uint32_t>(g_host->usable_kids.size());
}

int ch_usable_key_id_at(uint32_t index, uint8_t* out, uint32_t cap) {
  if (!g_host || cap < 16) return 1;
  std::lock_guard<std::mutex> lock(g_host->mu);
  if (index >= g_host->usable_kids.size()) return 1;
  memcpy(out, g_host->usable_kids[index].data(), 16);
  return 0;
}


struct BatchItem {
  const uint8_t* data;
  uint32_t data_len;
  const uint8_t* key_id;
  uint32_t key_id_len;
  const uint8_t* iv;
  uint32_t iv_len;
  const uint32_t* subs;
  uint32_t num_subs;
  uint32_t is_cbcs;
  uint32_t crypt_blocks;
  uint32_t skip_blocks;
};

static int decrypt_one_item(const BatchItem& item, std::vector<uint8_t>& out) {
  if (!g_host || !g_host->cdm) return 30;
  std::vector<SubsampleEntry> subsamples(item.num_subs);
  for (uint32_t i = 0; i < item.num_subs; ++i) {
    subsamples[i].clear_bytes = item.subs[i * 2];
    subsamples[i].cipher_bytes = item.subs[i * 2 + 1];
  }
  InputBuffer_2 in;
  memset(&in, 0, sizeof(in));
  in.data = item.data; in.data_size = item.data_len;
  in.encryption_scheme = item.is_cbcs ? EncryptionScheme::kCbcs : EncryptionScheme::kCenc;
  in.key_id = item.key_id; in.key_id_size = item.key_id_len;
  in.iv = item.iv; in.iv_size = item.iv_len;
  in.subsamples = subsamples.empty() ? nullptr : subsamples.data();
  in.num_subsamples = item.num_subs;
  in.pattern.crypt_byte_block = item.crypt_blocks;
  in.pattern.skip_byte_block = item.skip_blocks;

  class Block : public DecryptedBlock {
   public:
    Buffer* buf = nullptr;
    void SetDecryptedBuffer(Buffer* b) override { buf = b; }
    Buffer* DecryptedBuffer() override { return buf; }
    void SetTimestamp(int64_t) override {}
    int64_t Timestamp() const override { return 0; }
  } block;

  Status s = g_host->cdm->Decrypt(in, &block);
  if (s != Status::kSuccess) return 31 + static_cast<int>(s);
  Buffer* b = block.DecryptedBuffer();
  if (!b) return 40;
  out.assign(b->Data(), b->Data() + b->Size());
  b->Destroy();
  return 0;
}

// Decrypts a batch serially on the calling thread: ContentDecryptionModule::Decrypt
// is serialized per CDM instance and must run on the CDM's thread.
int ch_decrypt_batch(const BatchItem* items, uint32_t count,
                        uint32_t* out_lens, uint8_t** out_bytes) {
  if (!items || !count || !out_lens || !out_bytes) return 50;
  std::vector<std::vector<uint8_t>> results(count);
  uint64_t total = 0;
  for (uint32_t i = 0; i < count; ++i) {
    int rc = decrypt_one_item(items[i], results[i]);
    if (rc != 0) {
      for (auto& r : results) std::vector<uint8_t>().swap(r);
      return rc;
    }
    out_lens[i] = static_cast<uint32_t>(results[i].size());
    total += results[i].size();
    if (total > 512u * 1024u * 1024u) {
      for (auto& r : results) std::vector<uint8_t>().swap(r);
      return 51;
    }
  }
  uint8_t* buf = static_cast<uint8_t*>(malloc(total ? total : 1));
  if (!buf) return 52;
  size_t off = 0;
  for (uint32_t i = 0; i < count; ++i) {
    if (!results[i].empty()) memcpy(buf + off, results[i].data(), results[i].size());
    off += results[i].size();
  }
  *out_bytes = buf;
  return 0;
}

void ch_free(uint8_t* p) { free(p); }

}  // extern "C"
