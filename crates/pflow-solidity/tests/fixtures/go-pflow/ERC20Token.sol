// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

/// @title ERC20Token
/// @notice Generated from arcnet schema (version ERC-020:1.0.0)
/// @dev This contract was auto-generated from a Petri net model
/// @dev IMPORTANT: This contract includes basic access control. Review and enhance for production use.

contract ERC20Token {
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
    uint256 internal totalSupply;
    mapping(address => uint256) public balances;
    mapping(address => mapping(address => uint256)) public allowances;

    // ============ Events ============

    event Transfer(uint256 epoch, uint256 seq, address indexed from, address indexed to);
    event Approve(uint256 epoch, uint256 seq, address indexed owner, address spender);
    event TransferFrom(uint256 epoch, uint256 seq, address indexed caller, address indexed from, address indexed to);
    event Mint(uint256 epoch, uint256 seq, address indexed to);
    event Burn(uint256 epoch, uint256 seq, address indexed from);

    // ============ Constructor ============

    constructor() {
        contractOwner = msg.sender;
        emit OwnershipTransferred(address(0), msg.sender);
    }

    // ============ transfer ============

    function transfer(address from, address to, uint256 amount) external {
        require(balances[from] >= amount, "insufficient balance");
        require(to != address(0), "zero address");

        balances[from] -= amount;
        balances[to] += amount;

        emit Transfer(currentEpoch, eventSequence++, from, to);
    }

    // ============ approve ============

    function approve(address owner, address spender, uint256 amount) external {
        allowances[owner][spender] += amount;

        emit Approve(currentEpoch, eventSequence++, owner, spender);
    }

    // ============ transferFrom ============

    function transferFrom(address from, address to, uint256 amount) external {
        require(balances[from] >= amount, "insufficient balance");
        require(allowances[from][msg.sender] >= amount, "insufficient allowance");

        balances[from] -= amount;
        allowances[from][msg.sender] -= amount;
        balances[to] += amount;

        emit TransferFrom(currentEpoch, eventSequence++, msg.sender, from, to);
    }

    // ============ mint ============

    function mint(address to, uint256 amount) external onlyOwner {
        require(to != address(0), "zero address");

        balances[to] += amount;
        totalSupply += amount;

        emit Mint(currentEpoch, eventSequence++, to);
    }

    // ============ burn ============

    function burn(address from, uint256 amount) external {
        require(balances[from] >= amount, "insufficient balance");

        balances[from] -= amount;
        totalSupply -= amount;

        emit Burn(currentEpoch, eventSequence++, from);
    }

    // ============ View Functions ============

    function getTotalSupply() external view returns (uint256) {
        return totalSupply;
    }

    function balanceOf(address account) external view returns (uint256) {
        return balances[account];
    }

    function allowance(address owner, address spender) external view returns (uint256) {
        return allowances[owner][spender];
    }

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
