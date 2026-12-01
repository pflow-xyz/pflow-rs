// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

/// @title ERC1155Token
/// @notice Generated from arcnet schema (version ERC-1155:1.0.0)
/// @dev This contract was auto-generated from a Petri net model
/// @dev IMPORTANT: This contract includes basic access control. Review and enhance for production use.

contract ERC1155Token {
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
    mapping(uint256 => mapping(address => uint256)) public balances;
    mapping(address => mapping(address => bool)) public operators;
    mapping(uint256 => uint256) internal tokenSupply;

    // ============ Events ============

    event SafeTransferFrom(uint256 epoch, uint256 seq, address indexed from, address indexed to, uint256 tokenId);
    event SafeBatchTransferFrom(uint256 epoch, uint256 seq, address indexed from, address indexed to, uint256 tokenId);
    event SetApprovalForAll(uint256 epoch, uint256 seq, address indexed owner, address operator);
    event Mint(uint256 epoch, uint256 seq, address indexed to, uint256 tokenId);
    event Burn(uint256 epoch, uint256 seq, address indexed from, uint256 tokenId);

    // ============ Constructor ============

    constructor() {
        contractOwner = msg.sender;
        emit OwnershipTransferred(address(0), msg.sender);
    }

    // ============ safeTransferFrom ============

    function safeTransferFrom(address from, address to, uint256 tokenId, uint256 amount) external {
        require(balances[tokenId][from] >= amount, "insufficient balance");
        require(msg.sender == from || operators[from][msg.sender], "not authorized");

        balances[tokenId][from] -= amount;
        balances[tokenId][to] += amount;

        emit SafeTransferFrom(currentEpoch, eventSequence++, from, to, tokenId);
    }

    // ============ safeBatchTransferFrom ============

    function safeBatchTransferFrom(address from, address to, uint256 tokenId, uint256 amount) external {
        require(msg.sender == from || operators[from][msg.sender], "not authorized");

        balances[tokenId][from] -= amount;
        balances[tokenId][to] += amount;

        emit SafeBatchTransferFrom(currentEpoch, eventSequence++, from, to, tokenId);
    }

    // ============ setApprovalForAll ============

    function setApprovalForAll(address owner, address operator, uint256 amount) external {
        operators[owner][operator] = amount;

        emit SetApprovalForAll(currentEpoch, eventSequence++, owner, operator);
    }

    // ============ mint ============

    function mint(address to, uint256 tokenId, uint256 amount) external onlyOwner {
        balances[tokenId][to] += amount;
        tokenSupply[tokenId] += amount;

        emit Mint(currentEpoch, eventSequence++, to, tokenId);
    }

    // ============ burn ============

    function burn(address from, uint256 tokenId, uint256 amount) external {
        require(balances[tokenId][from] >= amount, "insufficient balance");
        require(msg.sender == from || operators[from][msg.sender], "not authorized");

        balances[tokenId][from] -= amount;
        tokenSupply[tokenId] -= amount;

        emit Burn(currentEpoch, eventSequence++, from, tokenId);
    }

    // ============ View Functions ============

    function balanceOf(address account) external view returns (uint256) {
        return balances[account];
    }

    function isApprovedForAll(address owner, address operator) external view returns (bool) {
        return operators[owner][operator];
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
