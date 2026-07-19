//! OPC-UA bridge: mirrors plant telemetry into an OPC-UA address space so an external
//! HMI can subscribe. This is the data-model half of "host an OPC-UA server for
//! external HMI"; the network endpoint would wrap `AddressSpace` with the
//! `foundryos-opcua` secure-channel framing.

use foundryos_opcua::AddressSpace;

/// Well-known node ids published by the supervisor.
pub mod nodes {
    /// Reactor melt temperature (raw u16 word).
    pub const REACTOR_TEMP: u32 = 1;
    /// Reactor off-gas pressure (raw u16 word).
    pub const REACTOR_PRESSURE: u32 = 2;
    /// Applied cell voltage (raw u16 word).
    pub const CELL_VOLTAGE: u32 = 3;
    /// Current safety state code (0=Nominal..4=ManualReset).
    pub const SAFETY_STATE: u32 = 4;
}

/// The supervisor's OPC-UA address space, updated each control cycle.
#[derive(Debug, Default)]
pub struct OpcuaHost {
    space: AddressSpace,
}

impl OpcuaHost {
    /// Create a host seeded with the published nodes.
    pub fn new() -> Self {
        let mut space = AddressSpace::default();
        space.put(nodes::REACTOR_TEMP, vec![0; 2]);
        space.put(nodes::REACTOR_PRESSURE, vec![0; 2]);
        space.put(nodes::CELL_VOLTAGE, vec![0; 2]);
        space.put(nodes::SAFETY_STATE, vec![0; 2]);
        Self { space }
    }

    /// Publish a telemetry sample. `value` is a raw u16 word; `state_code` is the
    /// safety state discriminant.
    pub fn publish(&mut self, temp: u16, pressure: u16, voltage: u16, state_code: u16) {
        self.space.write(nodes::REACTOR_TEMP, temp.to_le_bytes().to_vec());
        self.space.write(nodes::REACTOR_PRESSURE, pressure.to_le_bytes().to_vec());
        self.space.write(nodes::CELL_VOLTAGE, voltage.to_le_bytes().to_vec());
        self.space.write(nodes::SAFETY_STATE, state_code.to_le_bytes().to_vec());
    }

    /// Read a published node.
    pub fn read(&self, id: u32) -> Option<Vec<u8>> {
        self.space.read(id).map(|v| v.to_vec())
    }

    /// Borrow the underlying address space (for the network endpoint to serve).
    pub fn address_space(&self) -> &AddressSpace {
        &self.space
    }
}
