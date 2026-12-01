// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

/// @title Counter
/// @notice Generated from arcnet schema (version 1.0.0)
/// @dev This contract was auto-generated from a Petri net model
/// @dev IMPORTANT: This contract includes basic access control. Review and enhance for production use.

contract Counter {
    // ============ Access Control ============
    // Basic ownership model. For production, consider OpenZeppelin's Ownable or AccessControl.

    address public contractOwner;

    error Unauthorized();
    error ZeroAddress();

    modifier onlyOwner() {
        if (msg.sender != contractOwner) revert Unauthorized();
        _;
    }

    event OwnershipTransferred(address indexed previousOwner, address indexed newOwner);

    // ============ State Variables ============

    uint256 internal eventSequence;
    uint256 public count;

    // ============ Events ============

    event Increment(uint256 epoch, uint256 seq);
    event Decrement(uint256 epoch, uint256 seq);

    // ============ Constructor ============

    constructor() {
        contractOwner = msg.sender;
        emit OwnershipTransferred(address(0), msg.sender);
    }

    // ============ increment ============

    function increment(uint256 amount) external {
        count += amount;

        emit Increment(currentEpoch, eventSequence++);
    }

    // ============ decrement ============

    function decrement(uint256 amount, uint256 count) external {
        require(count > 0, "count > 0");

        count -= amount;

        emit Decrement(currentEpoch, eventSequence++);
    }

    // ============ View Functions ============

    // ============ Admin Functions ============

    /// @notice Transfer ownership to a new address
    /// @param newOwner The address to transfer ownership to
    function transferOwnership(address newOwner) external onlyOwner {
        if (newOwner == address(0)) revert ZeroAddress();
        emit OwnershipTransferred(contractOwner, newOwner);
        contractOwner = newOwner;
    }

    /// @notice Renounce ownership (BE CAREFUL - this is irreversible)
    function renounceOwnership() external onlyOwner {
        emit OwnershipTransferred(contractOwner, address(0));
        contractOwner = address(0);
    }

    // ============ Testing Helpers ============
    // WARNING: These functions are for local development/testing only.
    // NEVER deploy a contract with these functions to mainnet or any network with real value.

    address internal originalOwner;
    address internal previousOwner;

    /// @notice Allows any caller to become the contract owner (TESTING ONLY)
    /// @dev This is a backdoor for local Anvil testing - DO NOT USE IN PRODUCTION
    function unsafeBecomeOwner() external {
        if (originalOwner == address(0)) {
            originalOwner = contractOwner;
        }
        previousOwner = contractOwner;
        emit OwnershipTransferred(contractOwner, msg.sender);
        contractOwner = msg.sender;
    }

    /// @notice Restores the previous owner (TESTING ONLY)
    /// @dev This is a backdoor for local Anvil testing - DO NOT USE IN PRODUCTION
    function unsafeRestoreOwner() external {
        emit OwnershipTransferred(contractOwner, previousOwner);
        contractOwner = previousOwner;
    }

    /// @notice Restores the original owner from deployment (TESTING ONLY)
    /// @dev This is a backdoor for local Anvil testing - DO NOT USE IN PRODUCTION
    function unsafeRestoreOriginalOwner() external {
        emit OwnershipTransferred(contractOwner, originalOwner);
        contractOwner = originalOwner;
    }

}
