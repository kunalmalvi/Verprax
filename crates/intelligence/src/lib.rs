pub mod comparison;
pub mod contracts;
pub mod discovery;
pub mod scenarios;

pub use comparison::{assess_change_impact, compare_behaviour};
pub use contracts::{parse_and_validate_contract, ContractDocument, ContractValidationReport};
pub use discovery::{build_behaviour_graph, discover_workflows};
pub use scenarios::{generate_deterministic_scenarios, ScenarioCategory, ScenarioDefinition};
