#pragma once

#include <memory>

// In-process host for the Match Recorder Lua add-on: polls ipc/state.json, drives
// the D3D9/FFmpeg recorder and finalizes outputs in a worker thread.
class Controller
{
public:
	Controller();
	~Controller();

	bool Start();

	// Stops the controller thread, finalizes any active capture and waits for the
	// finalization worker. Returns true when every thread was joined and the object
	// can be destroyed; on false the worker is still finishing and the caller must
	// keep the module loaded.
	bool Shutdown();

private:
	struct Impl;
	std::unique_ptr<Impl> impl_;
};
